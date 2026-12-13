// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { computed, ref, shallowRef } from 'vue';
import { answer, api, ApiError, type Schemas } from '../api/client';
import { followEvents, type EventData, type EventName } from '../api/events';
import { guest } from '../role';

// What the screens show of the engine: read through the API at fixed paces (the status and the downloads every second,
// the uploads and the sources every two, the servers every ten, the clients met every thirty) and kept current between
// two readings by the engine's events.

export type Status = Schemas['Status'];
export type Download = Schemas['Download'];
export type Source = Schemas['Source'];
export type Upload = Schemas['Upload'];
export type Ban = Schemas['Ban'];
export type KnownClient = Schemas['KnownClient'];
export type Category = Schemas['Category'];
export type Server = Schemas['Server'];
export type SharedFile = Schemas['SharedFile'];
export type SharedDirectory = Schemas['SharedDirectory'];

/** Whether we are on an eD2K server, trying one, or on none. */
export type Connection = 'disconnected' | 'connecting' | 'connected';

/** A second of the rates, for the sparkline and the graphs. */
export interface RateSample {
    down: number;
    up: number;
}

// The rates kept: an hour of seconds.
const RATE_HISTORY = 3600;

export const status = shallowRef<Status | null>(null);
export const downloads = shallowRef<Download[]>([]);
export const sources = shallowRef<Source[]>([]);
export const uploads = shallowRef<Upload[]>([]);
export const bans = shallowRef<Ban[]>([]);
export const known = shallowRef<KnownClient[]>([]);
export const servers = shallowRef<Server[]>([]);
export const shared = shallowRef<SharedFile[]>([]);
export const categories = shallowRef<Category[]>([]);
export const preferences = shallowRef<Record<string, string>>({});
/** The incoming and temporary folders the engine uses, their defaults included; empty until read. */
export const folders = shallowRef<Schemas['Folders']>({ incoming: '', temp: '' });
export const rates = shallowRef<RateSample[]>([]);
export const connection = ref<Connection>('disconnected');
export const serverName = ref('');
/** The server we are on or trying, as host:port; empty on none. */
export const serverAddress = ref('');
export const lastLog = ref('');

/** A line of what the servers said: a session's start on a server (its name and address), or a line it sent. */
export interface ServerNote {
    sequence: number;
    time: string;
    kind: 'connected' | 'obfuscated' | 'message';
    text: string;
}

/** What the servers said in this window's time, with the start of each session. */
export const serverNotes = shallowRef<ServerNote[]>([]);
let noteSequence = 0;

function note(kind: ServerNote['kind'], text: string): void {
    serverNotes.value = [
        ...serverNotes.value,
        { sequence: ++noteSequence, time: new Date().toISOString(), kind, text },
    ].slice(-500);
}

/** The downloads completed while this window was open. */
export const completedCount = ref(0);
/** Why the engine could not be read, empty while it answers. */
export const unreachable = ref('');

/** The downloads running now, for the sidebar's count. */
export const running = computed(() => downloads.value.filter((d) => d.status === 'downloading').length);

type Listener<K extends EventName> = (data: EventData[K]) => void;
const listeners = new Map<EventName, Listener<never>[]>();

/** Runs {@code listener} on each event {@code name} of the engine. */
export function on<K extends EventName>(name: K, listener: Listener<K>): void {
    listeners.set(name, [...(listeners.get(name) ?? []), listener as Listener<never>]);
}

let ticks = 0;
let statusPoll = 0;
const inFlight = new Set<string>();

/** Runs a periodic poll only when the previous request for {@code key} has settled, preventing connection exhaustion. */
export function pollOnce(key: string, run: () => Promise<void>): void {
    if (inFlight.has(key)) {
        return;
    }
    inFlight.add(key);
    void run().finally(() => {
        inFlight.delete(key);
    });
}

/** Whether a status transition warrants an immediate reload of the shared files list. */
export function shouldReloadShared(previous: Status | null, current: Status): boolean {
    if (previous === null || current.hashing !== undefined) {
        return false;
    }
    return current.sharedFiles !== previous.sharedFiles || previous.hashing !== undefined;
}

/** Starts reading the engine: the first readings at once, then once a second. */
export function follow(): void {
    void readAll();
    window.setInterval(() => void tick(), 1000);
    followEvents(
        [
            'server.connecting',
            'server.connected',
            'server.disconnected',
            'server.message',
            'download.added',
            'download.removed',
            'download.completed',
            'message.received',
            'preferences.changed',
            'log',
            'update.status',
            'update.available',
            'update.ready',
            'update.restart',
        ],
        (name, data) => {
            react(name, data);
            for (const listener of listeners.get(name) ?? []) {
                (listener as Listener<typeof name>)(data);
            }
        },
    );
}

function react<K extends EventName>(name: K, data: EventData[K]): void {
    switch (name) {
        case 'server.connecting':
        case 'server.connected': {
            const server = (data as EventData['server.connected']).server;
            connection.value = name === 'server.connected' ? 'connected' : 'connecting';
            serverName.value = server?.name || server?.address || '';
            serverAddress.value = server?.address ?? '';
            if (name === 'server.connected') {
                const obfuscated = (data as { obfuscated?: boolean }).obfuscated === true;
                note(obfuscated ? 'obfuscated' : 'connected', `${server?.name ?? ''} (${server?.address ?? ''})`);
            }
            break;
        }
        case 'server.disconnected':
            connection.value = 'disconnected';
            serverName.value = '';
            serverAddress.value = '';
            break;
        case 'download.completed':
            completedCount.value++;
            void read(api().GET('/downloads'), downloads);
            break;
        case 'download.added':
        case 'download.removed':
            void read(api().GET('/downloads'), downloads);
            break;
        case 'preferences.changed':
            void readPreferences();
            break;
        case 'server.message':
            note('message', (data as EventData['server.message']).text ?? '');
            break;
        case 'log':
            lastLog.value = (data as EventData['log']).message ?? '';
            break;
        case 'lost':
            void readAll();
            break;
        default:
            break;
    }
}

async function tick(): Promise<void> {
    const poll = ++ticks;
    pollOnce('status', () => readStatus(poll));
    pollOnce('downloads', () => read(api().GET('/downloads'), downloads));
    if (ticks % 2 === 0) {
        pollOnce('uploads', () => read(api().GET('/uploads'), uploads));
        pollOnce('sources', () => read(api().GET('/sources'), sources));
        if (!guest) {
            pollOnce('bans', () => read(api().GET('/bans'), bans));
        }
    }
    if (ticks % 10 === 0) {
        pollOnce('servers', () => read(api().GET('/servers'), servers));
    }
    if (ticks % 15 === 0 && !guest) {
        pollOnce('shared', () => read(api().GET('/shared'), shared));
    }
    if (ticks % 30 === 0 && !guest) {
        pollOnce('known', () => read(api().GET('/clients/known'), known));
    }
}

async function readAll(): Promise<void> {
    await Promise.all([
        readStatus(++ticks),
        read(api().GET('/downloads'), downloads),
        read(api().GET('/uploads'), uploads),
        read(api().GET('/sources'), sources),
        read(api().GET('/servers'), servers),
        read(api().GET('/categories'), categories),
        readRates(),
        // A guest may not read the banned, the clients met, the shared files, the options or the log.
        ...(guest
            ? []
            : [
                  read(api().GET('/bans'), bans),
                  read(api().GET('/clients/known'), known),
                  read(api().GET('/shared'), shared),
                  readPreferences(),
                  readLastLog(),
              ]),
    ]);
}

async function readStatus(poll: number): Promise<void> {
    try {
        const s = await answer(api().GET('/status'));
        // A slow answer to an earlier poll must not hide the newer state already shown.
        if (poll < statusPoll) {
            return;
        }
        statusPoll = poll;
        const previous = status.value;
        status.value = s;
        if (!guest && shouldReloadShared(previous, s)) {
            pollOnce('shared', () => read(api().GET('/shared'), shared));
        }
        unreachable.value = '';
        if (s.server !== null && connection.value !== 'connected') {
            connection.value = 'connected';
            serverName.value = s.server.name || s.server.address;
            serverAddress.value = s.server.address;
        } else if (s.server === null && connection.value === 'connected') {
            connection.value = 'disconnected';
            serverName.value = '';
            serverAddress.value = '';
        }
        const next = [...rates.value, { down: s.downloadBytesPerSecond, up: s.uploadBytesPerSecond }];
        rates.value = next.length > RATE_HISTORY ? next.slice(next.length - RATE_HISTORY) : next;
    } catch (e) {
        unreachable.value = e instanceof ApiError ? e.message : String(e);
    }
}

async function read<T>(call: Promise<{ data?: T; error?: unknown; response: Response }>, into: { value: T }) {
    try {
        into.value = await answer(call);
    } catch {
        // The status tells when the engine does not answer.
    }
}

async function readPreferences(): Promise<void> {
    try {
        preferences.value = await answer(api().GET('/preferences'));
        // The folders follow the preferences, which leave those at their defaults empty.
        folders.value = await answer(api().GET('/folders'));
    } catch {
        // Kept as they were.
    }
}

// The last minutes of the rates the engine kept, so that the sparkline starts full.
async function readRates(): Promise<void> {
    try {
        const history = await answer(api().GET('/rates', { params: { query: { span: 600 } } }));
        if (rates.value.length <= 1) {
            rates.value = history.rates.map(([down, up]) => ({ down: down ?? 0, up: up ?? 0 }));
        }
    } catch {
        // The sparkline fills from now on.
    }
}

async function readLastLog(): Promise<void> {
    try {
        const lines = await answer(api().GET('/log'));
        lastLog.value = lines.at(-1)?.message ?? '';
    } catch {
        // Empty until the next line.
    }
}

/** Reads the categories again, after they changed. */
export function readCategories(): Promise<void> {
    return read(api().GET('/categories'), categories);
}

/** Reads the shared files again at once, after a change of ours. */
export function readShared(): Promise<void> {
    return read(api().GET('/shared'), shared);
}

/** Reads the downloads again at once, after a change of ours. */
export function readDownloads(): Promise<void> {
    return read(api().GET('/downloads'), downloads);
}
