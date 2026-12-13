// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { ref } from 'vue';
import type { Schemas } from './api/client';
import { count } from './format';
import { format, t } from './i18n';
import type { IconName } from './icons';
import type { Connection, Server, ServerNote, Status } from './model/engine';

// The networks' state in words, as the network's control, its place and the status strip tell it.

export type Tone = 'connected' | 'connecting' | '';

export interface NetworkWords {
    /** Connected, Connecting or Not connected, for both networks together. */
    state: string;
    /** What each network is at, while one runs: "High ID · Kad: Open". */
    detail: string;
    ed2k: string;
    kad: string;
    /** The server's users and files while connected, empty otherwise. */
    ed2kNote: string;
    /** Kad's contacts while it is up, empty otherwise. */
    kadNote: string;
    /** The tone of each network's dot: connected, partly (connecting, or Kad behind a firewall) or neither. */
    ed2kTone: Tone;
    kadTone: Tone;
    up: boolean;
    trying: boolean;
    ed2kUp: boolean;
    kadUp: boolean;
    kadRuns: boolean;
}

export function networkWords(connection: Connection, status: Status | null, serverName: string): NetworkWords {
    const kad = status?.kad ?? null;
    const kadUp = kad !== null && kad.connected;
    const ed2k =
        'eD2K: ' +
        (connection === 'disconnected'
            ? t('IDS_NOTCONNECTED')
            : connection === 'connecting'
              ? `${t('IDS_CONNECTING')} ${serverName}`
              : serverName + (status?.lowId ? ' (LowID)' : status?.clientId ? ' (HighID)' : ''));
    let kadText: string;
    if (kad === null) {
        kadText = 'Kad: ' + t('nj.kad.off');
    } else if (!kadUp) {
        kadText = 'Kad: ' + t('IDS_NOTCONNECTED');
    } else {
        // Behind a TCP firewall, whether UDP gets through tells if others still reach us, once tested.
        const udp =
            kad.firewalled && (kad.udpVerified || kad.udpFirewalled)
                ? ', ' + t(kad.udpFirewalled ? 'nj.kad.udpFirewalled' : 'nj.kad.udpOpen')
                : '';
        kadText = 'Kad: ' + (kad.firewalled ? t('IDS_FIREWALLED') : t('IDS_KADOPEN')) + udp;
    }
    const up = connection === 'connected' || kadUp;
    const trying = !up && (connection === 'connecting' || kad !== null);
    const ed2kShort =
        connection === 'connected'
            ? status?.lowId
                ? t('IDS_IDLOW')
                : status?.clientId
                  ? t('IDS_IDHIGH')
                  : serverName
            : connection === 'connecting'
              ? 'eD2K: ' + t('IDS_CONNECTING')
              : 'eD2K: ' + t('IDS_NOTCONNECTED');
    return {
        state: t(up ? 'IDS_CONNECTED' : trying ? 'IDS_CONNECTING' : 'IDS_NOTCONNECTED'),
        // Nothing to add while neither network runs: the state says it all.
        detail: up || trying ? `${ed2kShort} · ${kadText}` : '',
        ed2k,
        kad: kadText,
        ed2kNote:
            connection === 'connected' && status?.server
                ? t('nj.status.server', count(status.server.users), count(status.server.files))
                : '',
        kadNote: kadUp ? `${t('IDS_KADCONTACTLAB')}: ${count(kad.contacts)}` : '',
        ed2kTone: connection === 'disconnected' ? '' : connection,
        kadTone: kad === null ? '' : kadUp && !kad.firewalled ? 'connected' : 'connecting',
        up,
        trying,
        ed2kUp: connection === 'connected',
        kadUp,
        kadRuns: kad !== null,
    };
}

/**
 * The users and files of the networks we are on: on eD2K, all the {@code servers} of the list that answer; on Kad, the
 * estimate of the network, in brackets when both are up.
 */
export function networkCounts(status: Status | null, servers: Server[]): string {
    const kad = status?.kad?.connected ? status.kad : null;
    let users = 0;
    let files = 0;
    if (status?.server) {
        for (const s of servers) {
            if (s.failed === 0) {
                users += s.users;
                files += s.files;
            }
        }
        if (kad !== null) {
            return format(t('nj.status.networks'), [count(users), count(kad.users), count(files), count(kad.files)]);
        }
    } else if (kad !== null) {
        users = kad.users;
        files = kad.files;
    }
    return format(t('nj.status.server'), [count(users), count(files)]);
}

// What the router answered through UPnP, by the answer's name in the API.
const FORWARDING: Record<NonNullable<Status['forwarding']>, string> = {
    off: 'nj.ports.forwarding.OFF',
    asking: 'nj.ports.forwarding.ASKING',
    forwarded: 'nj.ports.forwarding.FORWARDED',
    partly: 'nj.ports.forwarding.PARTLY',
    refused: 'nj.ports.forwarding.REFUSED',
    no_router: 'nj.ports.forwarding.NO_ROUTER',
    failed: 'nj.ports.forwarding.FAILED',
};

/** A card of the network screen: its headline, the technical term for it, its icon and tone, and the lines under it. */
export interface Card {
    headline: string;
    /** The technical term of the headline, such as High ID, for its tooltip; empty for none. */
    term: string;
    icon: 'CHECK_CIRCLE' | 'WARNING' | 'HOURGLASS' | 'CLOUD_OFF' | '';
    tone: 'success' | 'warning' | 'connecting' | '';
    detail: string[];
}

/** The state of eD2K, Kad and the ports in plain words, as the network screen's cards tell it. */
export function networkCards(
    connection: Connection,
    status: Status | null,
    serverName: string,
    preferences: Record<string, string>,
): { ed2k: Card; kad: Card; ports: Card } {
    let ed2k: Card;
    if (connection === 'connected') {
        const low = status?.lowId ?? false;
        const s = status?.server;
        ed2k = {
            headline: t(low ? 'nj.network.unreachable' : 'nj.network.reachable'),
            term: t(low ? 'IDS_IDLOW' : 'IDS_IDHIGH'),
            icon: low ? 'WARNING' : 'CHECK_CIRCLE',
            tone: low ? 'warning' : 'success',
            detail: [serverName, ...(s ? [t('nj.status.server', count(s.users), count(s.files))] : [])],
        };
    } else if (connection === 'connecting') {
        ed2k = {
            headline: t('IDS_CONNECTING'),
            term: '',
            icon: 'HOURGLASS',
            tone: 'connecting',
            detail: [serverName],
        };
    } else {
        ed2k = { headline: t('IDS_NOTCONNECTED'), term: '', icon: 'CLOUD_OFF', tone: '', detail: [] };
    }
    const k = status?.kad ?? null;
    let kad: Card;
    if (k === null) {
        kad = { headline: t('nj.kad.off'), term: '', icon: 'CLOUD_OFF', tone: '', detail: [] };
    } else if (!k.connected) {
        kad = { headline: t('IDS_CONNECTING'), term: '', icon: 'HOURGLASS', tone: 'connecting', detail: [] };
    } else {
        // Behind a TCP firewall, whether UDP gets through tells if others still reach us, once tested.
        kad = {
            headline: t(k.firewalled ? 'nj.network.unreachable' : 'nj.network.reachable'),
            term: t(k.firewalled ? 'IDS_FIREWALLED' : 'IDS_KADOPEN'),
            icon: k.firewalled ? 'WARNING' : 'CHECK_CIRCLE',
            tone: k.firewalled ? 'warning' : 'success',
            detail: [
                `${t('IDS_KADCONTACTLAB')}: ${count(k.contacts)}`,
                ...(k.firewalled && (k.udpVerified || k.udpFirewalled)
                    ? [t(k.udpFirewalled ? 'nj.kad.udpFirewalled' : 'nj.kad.udpOpen')]
                    : []),
            ],
        };
    }
    // The numbers read left to right in every language; UDP is open while Kad runs.
    const forwarding = FORWARDING[status?.forwarding ?? 'off'];
    const gluetun = status?.gluetun;
    const gluetunLine = gluetun
        ? gluetun.error
            ? t('nj.ports.gluetun.error', gluetun.error)
            : gluetun.port
              ? t('nj.ports.gluetun.synced', String(gluetun.port)) + (gluetun.publicIp ? ` (${gluetun.publicIp})` : '')
              : t('nj.ports.gluetun.waiting')
        : null;
    const ports: Card = {
        headline: `TCP ${preferences['net.tcpPort'] ?? status?.tcpPort ?? ''}${k ? ` · UDP ${k.udpPort}` : ''}`,
        term: '',
        icon: '',
        tone: '',
        detail: [
            ...(gluetunLine !== null ? [gluetunLine] : [t(forwarding, status?.router ?? '')]),
            ...(status?.publicIpv6 ? [`IPv6: ${status.publicIpv6}`] : []),
            `${t('nj.network.natTraversal')}: ${t(status?.routerTraversal && k !== null ? 'IDS_YES' : 'IDS_NO')}`,
        ],
    };
    return { ed2k, kad, ports };
}

export type PortTest = Schemas['PortTest'];

/** What a test of the ports found of one thing: its kind, which gives the icon and its tone, and its words. */
export interface PortLine {
    kind: 'open' | 'closed' | 'testing' | 'unknown' | 'warning' | 'off';
    icon: IconName;
    text: string;
}

const PORT_ICONS: Record<PortLine['kind'], IconName> = {
    open: 'CHECK_CIRCLE',
    closed: 'BLOCK',
    testing: 'HOURGLASS',
    unknown: 'HELP',
    warning: 'WARNING',
    off: 'REMOVE_CIRCLE',
};

const REACH: Record<PortTest['tcp'], string> = {
    testing: 'nj.ports.reach.TESTING',
    open: 'nj.ports.reach.OPEN',
    closed: 'nj.ports.reach.CLOSED',
    unknown: 'nj.ports.reach.UNKNOWN',
};

function portLine(kind: PortLine['kind'], text: string): PortLine {
    return { kind, icon: PORT_ICONS[kind], text };
}

/**
 * What {@code test} found as far as it went: the router's answer through UPnP, then whether others reach the TCP and
 * the UDP port; Kad's slow UDP test says so while it runs.
 */
export function portLines(test: PortTest): PortLine[] {
    const forwarding =
        test.forwarding === 'off'
            ? 'off'
            : test.forwarding === 'asking'
              ? 'testing'
              : test.forwarding === 'forwarded'
                ? 'open'
                : 'warning';
    const udp =
        test.udpPort === 0
            ? portLine('off', t('nj.ports.noKad'))
            : portLine(
                  test.udp,
                  t(REACH[test.udp], 'UDP', String(test.udpPort)) +
                      (test.udp === 'testing' ? ` ${t('nj.ports.udpSlow')}` : ''),
              );
    return [
        portLine(forwarding, t(FORWARDING[test.forwarding], test.router)),
        portLine(test.tcp, t(REACH[test.tcp], 'TCP', String(test.tcpPort))),
        udp,
    ];
}

// host:port, the host a name, an IPv4 address or an IPv6 address in brackets.
const HOST_PORT = /^(\[[0-9A-Fa-f:.]+\]|[^\s:/?#[\]@\\]+):(\d{1,5})$/;

/** {@code text} as host:port when it is an address of a server or a node, null otherwise. */
export function hostPort(text: string): string | null {
    const m = HOST_PORT.exec(text.trim());
    const port = Number(m?.[2] ?? 0);
    if (m === null || port < 1 || port > 65_535) {
        return null;
    }
    try {
        // The platform's parser of web addresses checks the host: an IP address or a well-formed name.
        new URL(`http://${m[1]}/`);
    } catch {
        return null;
    }
    return `${m[1]}:${port}`;
}

/** {@code text} as an http or https address with a host, null otherwise. */
export function webAddress(text: string): URL | null {
    try {
        const url = new URL(text.trim());
        return (url.protocol === 'http:' || url.protocol === 'https:') && url.hostname !== '' ? url : null;
    } catch {
        return null;
    }
}

/** The well-known lists offered while no address of one was used. */
export const SUGGESTED_URLS = {
    serverMet: 'https://upd.emule-security.org/server.met',
    nodesDat: 'https://upd.emule-security.org/nodes.dat',
} as const;

export type UrlHistory = keyof typeof SUGGESTED_URLS;

const URL_HISTORY_SIZE = 10;

/** The addresses of the lists that worked, the latest first. */
export function urlHistory(name: UrlHistory): string[] {
    try {
        const saved = JSON.parse(localStorage.getItem(`njmule.history.${name}`) ?? '[]') as unknown;
        return Array.isArray(saved) ? saved.filter((h): h is string => typeof h === 'string') : [];
    } catch {
        return [];
    }
}

/** Remembers {@code url}, which worked, at the top of its history. */
export function rememberUrl(name: UrlHistory, url: string): void {
    keepUrls(name, [url, ...urlHistory(name).filter((h) => h !== url)]);
}

/** Starts an empty history with the web addresses among {@code typed}, the newest first, such as eMule's. */
export function seedUrlHistory(name: UrlHistory, typed: string[]): void {
    if (urlHistory(name).length === 0) {
        keepUrls(name, [...new Set(typed.map((u) => u.trim()).filter((u) => webAddress(u) !== null))]);
    }
}

function keepUrls(name: UrlHistory, urls: string[]): void {
    try {
        localStorage.setItem(`njmule.history.${name}`, JSON.stringify(urls.slice(0, URL_HISTORY_SIZE)));
    } catch {
        // Not kept beyond this window.
    }
}

/** A server, or a server list to fetch, found in an eD2K link. */
export type ServerLinkFound = { kind: 'server'; address: string } | { kind: 'list'; url: string };

const SERVER_LINK = /ed2k:\/\/\|server\|([^|\s]+)\|(\d{1,5})\||ed2k:\/\/\|serverlist\|([^|\s]+)\|/gi;

/** The servers and server lists of the eD2K links in {@code text}, in their order. */
export function serverLinks(text: string): ServerLinkFound[] {
    const found: ServerLinkFound[] = [];
    for (const m of text.matchAll(SERVER_LINK)) {
        if (m[1] !== undefined) {
            const address = hostPort(`${m[1].includes(':') ? `[${m[1]}]` : m[1]}:${m[2]}`);
            if (address !== null) {
                found.push({ kind: 'server', address });
            }
        } else if (m[3] !== undefined && webAddress(m[3]) !== null) {
            found.push({ kind: 'list', url: m[3] });
        }
    }
    return found;
}

/** The eD2K link of the server at {@code address}, host:port. */
export function serverLink(address: string): string {
    const at = address.lastIndexOf(':');
    const host = address.substring(0, at).replace(/^\[(.*)\]$/, '$1');
    return `ed2k://|server|${host}|${address.substring(at + 1)}|/`;
}

/** The last four lines the server said since the latest session started, in {@code notes}. */
export function lastSaid(notes: readonly ServerNote[]): string[] {
    let lines: string[] = [];
    for (const n of notes) {
        if (n.kind === 'message') {
            lines.push(n.text);
        } else {
            lines = [];
        }
    }
    return lines.slice(-4);
}

/** The last line of the log reset, kept while the window is open: the log shows only the lines after it. */
export const logFrom = ref(0);

/** The last note of the servers reset, kept while the window is open: their information shows only those after it. */
export const notesFrom = ref(0);

/** The date and time of a log line, as the system writes them. */
export function logTime(time: string, locale?: string): string {
    return new Date(time).toLocaleString(locale, {
        year: 'numeric',
        month: 'numeric',
        day: 'numeric',
        hour: 'numeric',
        minute: '2-digit',
        second: '2-digit',
    });
}
