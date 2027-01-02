<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import type { ColumnDef } from '@tanstack/vue-table';
import { useVirtualizer } from '@tanstack/vue-virtual';
import {
    ContextMenuContent,
    ContextMenuItem,
    ContextMenuPortal,
    ContextMenuRoot,
    ContextMenuSeparator,
    ContextMenuSub,
    ContextMenuSubContent,
    ContextMenuSubTrigger,
    ContextMenuTrigger,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
} from 'reka-ui';
import { computed, h, nextTick, onMounted, ref, shallowRef, watch } from 'vue';
import { ApiError, answer, api, type Schemas } from '../api/client';
import { ask } from '../ask';
import { copyStreamLink, filesHere, isMediaFile, revealFile } from '../files';
import { count, size } from '../format';
import { t } from '../i18n';
import { htmlLinks } from '../links';
import { folders, readShared, shared, status, type SharedDirectory, type SharedFile } from '../model/engine';
import type { Platform } from '../platform';
import {
    fileKind,
    hashingText,
    holds,
    mayHoldPersonalFiles,
    nameOf,
    parentOf,
    placeKey,
    places,
    shownPlaces,
    treeMove,
    type Place,
} from '../shared';
import { message, problem } from '../toasts';
import { kindIcon } from '../transfers';
import CollectionCreateDialog from '../dialogs/CollectionCreateDialog.vue';
import CollectionViewDialog from '../dialogs/CollectionViewDialog.vue';
import CommentDialog from '../dialogs/CommentDialog.vue';
import MassRenameDialog from '../dialogs/MassRenameDialog.vue';
import MediaInfoDialog from '../dialogs/MediaInfoDialog.vue';
import { verdictWarning } from '../confidence';
import DataTable, { type ColumnMeta } from '../ui/DataTable.vue';
import EmptyState from '../ui/EmptyState.vue';
import FileIcon from '../ui/FileIcon.vue';
import Icon from '../ui/Icon.vue';
import Segments from '../ui/Segments.vue';
import Tip from '../ui/Tip.vue';

// The shared files: the only way to share a folder and the tree of the places beside them, what to do with the place
// chosen under it; the files of that place, narrowed by name, with this run's counters or every run's.

const props = defineProps<{ platform: Platform }>();

// The sign of a file that holds something else than its name tells.
function misnamed(file: SharedFile) {
    const told = verdictWarning(file.containerVerdict, t);
    return told === null
        ? null
        : h(Tip, { text: told }, () =>
              h('span', { class: 'misnamed', role: 'img', 'aria-label': told }, [h(Icon, { name: 'WARNING' })]),
          );
}

type Counter = 'session' | 'total';
type Priority = Schemas['UploadPriority'];
type PowerShareMode = Schemas['PowerShareFileMode'];

const directories = shallowRef<SharedDirectory[]>([]);
const chosenPlace = ref<{ kind: Place['kind']; path: string }>({ kind: 'all', path: '' });
const counter = ref<Counter>('session');
const filter = ref('');
const selected = ref<string[]>([]);
const moreTrigger = ref<InstanceType<typeof DropdownMenuTrigger> | null>(null);
const priorityTrigger = ref<InstanceType<typeof DropdownMenuTrigger> | null>(null);
const filterBox = ref<HTMLInputElement | null>(null);

const PRIORITIES: { value: Priority; key: string }[] = [
    { value: 'very_low', key: 'IDS_PRIOVERYLOW' },
    { value: 'low', key: 'IDS_PRIOLOW' },
    { value: 'normal', key: 'IDS_PRIONORMAL' },
    { value: 'high', key: 'IDS_PRIOHIGH' },
    { value: 'release', key: 'IDS_PRIORELEASE' },
    { value: 'auto', key: 'IDS_PRIOAUTO' },
];

const POWER_SHARE_MODES: { value: PowerShareMode; key: string }[] = [
    { value: 'default', key: 'nj.powerShare.default' },
    { value: 'auto', key: 'nj.powerShare.auto' },
    { value: 'on', key: 'nj.powerShare.on' },
    { value: 'off', key: 'nj.powerShare.off' },
];

function powerShareLabel(file: SharedFile): string {
    const base = t(POWER_SHARE_MODES.find((m) => m.value === file.powerShare)?.key ?? 'nj.powerShare.default');
    return file.powerShareActive ? `${base} (${t('nj.powerShare.active')})` : base;
}

const COUNTERS = computed(() => [
    { value: 'session' as const, title: t('IDS_STATS_SESSION') },
    { value: 'total' as const, title: t('IDS_STATS_CUMULATIVE') },
]);

// The folder the engine uses, the default one included, as the preference is empty while at its default.
const incoming = computed(() => folders.value.incoming);
const individualCount = computed(() => shared.value.filter((f) => f.individual).length);
const tree = computed(() =>
    places(
        directories.value,
        incoming.value,
        shared.value.map((f) => f.path),
        individualCount.value,
    ),
);
const flat = computed(() => tree.value.flatMap((p) => [p, ...p.children]));
const place = computed(
    () =>
        flat.value.find((p) => p.kind === chosenPlace.value.kind && p.path === chosenPlace.value.path) ??
        tree.value[0]!,
);

const inPlace = computed(() => shared.value.filter((f) => holds(place.value, f.path, f.individual)));
const inPlaceSize = computed(() => inPlace.value.reduce((s, f) => s + f.size, 0));
const shown = computed(() => {
    const words = filter.value
        .trim()
        .toLowerCase()
        .split(/\s+/)
        .filter((w) => w !== '');
    return inPlace.value.filter((f) => words.every((w) => f.name.toLowerCase().includes(w)));
});
const chosen = computed(() => shared.value.filter((f) => selected.value.includes(f.hash)));
const unshareableChosen = computed(() => chosen.value.filter((f) => f.unshareable));
const hashingBanner = computed(() => hashingText(status.value?.hashing, t));

function placeName(p: Place): string {
    switch (p.kind) {
        case 'all':
            return t('nj.shared.all');
        case 'incoming':
            return t('IDS_PW_INCOMING');
        case 'individual':
            return t('nj.shared.individual');
        case 'folder':
            return p.path;
        default:
            return nameOf(p.path);
    }
}

function placeIcon(p: Place): 'SHARED' | 'DOWNLOAD' | 'FILE' | 'FOLDER_OPEN' {
    switch (p.kind) {
        case 'all':
            return 'SHARED';
        case 'incoming':
            return 'DOWNLOAD';
        case 'individual':
            return 'FILE';
        default:
            return 'FOLDER_OPEN';
    }
}

// The folders opened in the tree; every folder starts collapsed and opens with its arrow, double click or keyboard.
const opened = ref<Set<string>>(new Set());
const shownTree = computed(() => shownPlaces(tree.value, opened.value));
const placeIndex = computed(() => shownTree.value.findIndex((p) => placeKey(p) === placeKey(place.value)));
const placesBox = ref<HTMLUListElement | null>(null);
const PLACE_ROW = 34;
const treeVirtualizer = useVirtualizer(
    computed(() => ({
        count: shownTree.value.length,
        getScrollElement: () => placesBox.value,
        estimateSize: () => PLACE_ROW,
        overscan: 10,
    })),
);
const virtualPlaces = computed(() =>
    treeVirtualizer.value.getVirtualItems().flatMap((v) => {
        const p = shownTree.value[v.index];
        return p === undefined ? [] : [{ v, p }];
    }),
);

function choosePlace(p: Place): void {
    chosenPlace.value = { kind: p.kind, path: p.path };
}

function isOpen(p: Place): boolean {
    return opened.value.has(placeKey(p));
}

// Closing the folder of the subfolder chosen chooses the folder.
function toggle(p: Place): void {
    const key = placeKey(p);
    const next = new Set(opened.value);
    if (next.delete(key)) {
        opened.value = next;
        if (p.children.some((c) => placeKey(c) === placeKey(place.value))) {
            choosePlace(p);
        }
    } else {
        next.add(key);
        opened.value = next;
    }
}

async function treeKey(e: KeyboardEvent): Promise<void> {
    const move = treeMove(e.key, tree.value, opened.value, place.value, document.documentElement.dir === 'rtl');
    if (move === null) {
        return;
    }
    e.preventDefault();
    if (move.toggle) {
        toggle(move.toggle);
    }
    if (move.choose) {
        choosePlace(move.choose);
        await nextTick();
        if (placeIndex.value >= 0) {
            treeVirtualizer.value.scrollToIndex(placeIndex.value, { align: 'auto' });
        }
    }
}

function stat(f: SharedFile, session: keyof SharedFile['statistics'], total: keyof SharedFile['statistics']): number {
    return counter.value === 'session' ? f.statistics[session] : f.statistics[total];
}

const numeric: ColumnMeta = { numeric: true };

const columns: ColumnDef<any, SharedFile, any>[] = [
    {
        id: 'name',
        header: t('IDS_DL_FILENAME'),
        accessorFn: (f: SharedFile) => f.name,
        size: 340,
        minSize: 100,
        cell: ({ row }: any) =>
            h(Tip, { text: (row.original as SharedFile).name }, () =>
                h('span', { class: 'name-cell' }, [
                    h(FileIcon, {
                        name: (row.original as SharedFile).name,
                        kind: kindIcon(fileKind((row.original as SharedFile).name)),
                    }),
                    h('span', { class: 'ellipsis', dir: 'auto' }, (row.original as SharedFile).name),
                    misnamed(row.original as SharedFile),
                ]),
            ),
    },
    {
        id: 'size',
        header: t('IDS_DL_SIZE'),
        accessorFn: (f: SharedFile) => f.size,
        size: 85,
        meta: numeric,
        cell: ({ getValue }: any) => size(getValue()),
    },
    {
        // Sorted by level, from Very low to Release, then Auto.
        id: 'priority',
        header: t('IDS_PRIORITY'),
        accessorFn: (f: SharedFile) =>
            Math.max(
                0,
                PRIORITIES.findIndex((p) => p.value === f.priority),
            ),
        size: 95,
        cell: ({ getValue }: any) => t(PRIORITIES[getValue() as number]!.key),
    },
    {
        id: 'powerShare',
        header: t('nj.shared.powerShare'),
        accessorFn: (f: SharedFile) => (f.powerShareActive ? 2 : f.powerShare === 'default' ? 0 : 1),
        size: 120,
        meta: { hidden: true } satisfies ColumnMeta,
        cell: ({ row }: any) => powerShareLabel(row.original as SharedFile),
    },
    {
        id: 'completeSources',
        header: t('nj.shared.completeSources'),
        accessorFn: (f: SharedFile) => f.completeSources ?? -1,
        size: 110,
        meta: { numeric: true, hidden: true } satisfies ColumnMeta,
        cell: ({ row }: any) => {
            const n = (row.original as SharedFile).completeSources;
            return n === null || n === undefined ? '—' : count(n);
        },
    },
    {
        id: 'requests',
        header: t('IDS_SF_REQUESTS'),
        accessorFn: (f: SharedFile) => stat(f, 'requests', 'totalRequests'),
        size: 85,
        meta: numeric,
    },
    {
        id: 'accepted',
        header: t('IDS_SF_ACCEPTS'),
        accessorFn: (f: SharedFile) => stat(f, 'accepted', 'totalAccepted'),
        size: 100,
        meta: { numeric: true, hidden: true } satisfies ColumnMeta,
    },
    {
        id: 'transferred',
        header: t('IDS_SF_TRANSFERRED'),
        accessorFn: (f: SharedFile) => stat(f, 'transferred', 'totalTransferred'),
        size: 110,
        meta: numeric,
        cell: ({ getValue }: any) => size(getValue()),
    },
    {
        id: 'folder',
        header: t('nj.shared.folder'),
        accessorFn: (f: SharedFile) => parentOf(f.path),
        size: 260,
        meta: { hidden: true } satisfies ColumnMeta,
        // A path reads left to right in every language.
        cell: ({ getValue }: any) => h('span', { dir: 'ltr' }, getValue() as string),
    },
];

async function readDirectories(): Promise<void> {
    try {
        directories.value = await answer(api().GET('/shared/directories'));
    } catch {
        // Kept as they were.
    }
}

// Sharing or unsharing changes the files shared, wherever it was done: the folders are read again then.
watch(
    () => shared.value.length,
    () => void readDirectories(),
);

async function chooseDirectory(): Promise<void> {
    const chosenFolder = await props.platform.chooseFolder(t('nj.shared.shareFolder'));
    if (chosenFolder === null) {
        return;
    }
    if (mayHoldPersonalFiles(chosenFolder)) {
        await shareEverything(chosenFolder, true);
        return;
    }
    const first = await ask({
        title: t('nj.shared.shareTitle'),
        text: t('nj.shared.shareText'),
        names: [chosenFolder],
        namesFirst: true,
        check: { label: t('IDS_SHAREDIRSUB'), value: true },
        yes: t('nj.shared.share'),
        no: t('IDS_CANCEL'),
    });
    if (first === null) {
        return;
    }
    // A folder the engine knows to be personal comes back as a conflict.
    if (!(await share(chosenFolder, first.check, false))) {
        await shareEverything(chosenFolder, first.check);
    }
}

// A whole drive or a personal folder, shared only when the user insists; the default is choosing another one.
async function shareEverything(path: string, subdirectories: boolean): Promise<void> {
    const a = await ask({
        title: t('nj.shared.shareAllTitle'),
        text: t('nj.shared.sensitiveText'),
        names: [path],
        namesFirst: true,
        check: { label: t('IDS_SHAREDIRSUB'), value: subdirectories },
        note: t('nj.shared.asksAlso'),
        warning: true,
        yes: t('nj.shared.shareAll'),
        no: t('nj.shared.chooseOther'),
        risky: true,
    });
    if (a === null) {
        await chooseDirectory();
        return;
    }
    await share(path, a.check, true);
}

/** Shares {@code path}; false when the engine asks first whether to share a folder that may hold personal files. */
async function share(path: string, subdirectories: boolean, everything: boolean): Promise<boolean> {
    try {
        await answer(api().POST('/shared/directories', { body: { path, subdirectories, everything } }));
        await Promise.all([readDirectories(), readShared()]);
        return true;
    } catch (e) {
        if (e instanceof ApiError && e.status === 409 && !everything) {
            return false;
        }
        problem((e as Error).message);
        return true;
    }
}

async function unshare(): Promise<void> {
    if (place.value.kind !== 'folder') {
        return;
    }
    try {
        await answer(api().DELETE('/shared/directories', { params: { query: { path: place.value.path } } }));
        chosenPlace.value = { kind: 'all', path: '' };
        await Promise.all([readDirectories(), readShared()]);
    } catch (e) {
        problem((e as Error).message);
    }
}

async function chooseFiles(): Promise<void> {
    const picked = await props.platform.chooseFiles(t('nj.shared.shareFiles'));
    if (picked.length === 0) {
        return;
    }
    for (const path of picked) {
        try {
            await answer(api().POST('/shared/files', { body: { path } }));
        } catch (e) {
            problem((e as Error).message);
        }
    }
    await readShared();
}

async function unshareFiles(): Promise<void> {
    if (unshareableChosen.value.length === 0) {
        return;
    }
    for (const f of unshareableChosen.value) {
        try {
            await answer(api().DELETE('/shared/files', { params: { query: { path: f.path } } }));
        } catch (e) {
            problem((e as Error).message);
        }
    }
    await readShared();
}

async function subfolders(on: boolean): Promise<void> {
    if (place.value.kind === 'folder' && on !== place.value.subdirectories) {
        await share(place.value.path, on, true);
    }
}

// A page, or a window on another computer's njMule, cannot open the folders of the computer njMule runs on: it says so.
async function openHere(folder: string): Promise<void> {
    if (!filesHere(props.platform)) {
        message(t('nj.remote.elsewhere'));
    } else if (!(await props.platform.openFolder(folder))) {
        problem(folder);
    }
}

async function openPlace(): Promise<void> {
    if (place.value.kind !== 'all' && place.value.kind !== 'individual') {
        await openHere(place.value.path);
    }
}

// One file at a time, as renaming.
// The folder of the one file chosen, the file selected where the file manager can.
async function openFolder(): Promise<void> {
    if (chosen.value.length === 1) {
        await revealFile(props.platform, chosen.value[0]!.name, chosen.value[0]!.path);
    }
}

async function prioritize(priority: Priority): Promise<void> {
    for (const f of chosen.value) {
        try {
            await answer(
                api().PUT('/shared/{hash}/priority', { params: { path: { hash: f.hash } }, body: { priority } }),
            );
        } catch (e) {
            problem((e as Error).message);
        }
    }
    await readShared();
}

async function setPowerShare(mode: PowerShareMode): Promise<void> {
    for (const f of chosen.value) {
        try {
            await answer(
                api().PUT('/shared/{hash}/powershare', { params: { path: { hash: f.hash } }, body: { mode } }),
            );
        } catch (e) {
            problem((e as Error).message);
        }
    }
    await readShared();
}

// Our comment and rating of one file, and what others said of it.
const commenting = ref(false);
const commented = ref<SharedFile | null>(null);
const creatingCollection = ref(false);
const openingCollection = ref(false);
const massRenaming = ref(false);
const inspectingMedia = ref(false);
const mediaFile = ref<SharedFile | null>(null);

function inspectMedia(): void {
    if (chosen.value.length === 1) {
        mediaFile.value = chosen.value[0]!;
        inspectingMedia.value = true;
    }
}

function comment(): void {
    if (chosen.value.length === 1) {
        commented.value = chosen.value[0]!;
        commenting.value = true;
    }
}

async function rename(): Promise<void> {
    const f = chosen.value[0];
    if (f === undefined || chosen.value.length !== 1) {
        return;
    }
    const a = await ask({
        title: t('nj.shared.renameTitle'),
        field: { label: t('nj.shared.newName'), value: f.name, hint: t('nj.shared.renameHint') },
        yes: t('IDS_RENAME'),
        no: t('IDS_CANCEL'),
    });
    if (a !== null && a.field !== '' && a.field !== f.name) {
        try {
            await answer(
                api().PUT('/shared/{hash}/name', { params: { path: { hash: f.hash } }, body: { name: a.field } }),
            );
            await readShared();
        } catch (e) {
            problem((e as Error).message);
        }
    }
}

async function copyLinks(html: boolean): Promise<void> {
    const links = chosen.value.map((f) => ({ link: f.link, name: f.name }));
    try {
        await navigator.clipboard.writeText(html ? htmlLinks(links) : links.map((l) => l.link).join('\n'));
    } catch (e) {
        problem((e as Error).message);
    }
}

// Ctrl+F finds among the files, as in the transfers, while the focus is with them.
function filesKey(e: KeyboardEvent): void {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        filterBox.value?.focus();
        e.preventDefault();
    }
}

onMounted(() => void readDirectories());
</script>

<template>
    <div class="screen">
        <aside class="shared-side">
            <div class="share-actions">
                <button id="share-folder" class="button accent wide" @click="chooseDirectory">
                    <Icon name="FOLDER_ADD" />{{ t('nj.shared.shareFolder') }}
                </button>
                <button id="share-files" class="button wide" @click="chooseFiles">
                    <Icon name="FILE_ADD" />{{ t('nj.shared.shareFiles') }}
                </button>
            </div>
            <!-- A right click on a folder chooses it and opens what can be done with it. -->
            <ContextMenuRoot>
                <ContextMenuTrigger as-child>
                    <ul
                        id="shared-places"
                        ref="placesBox"
                        class="shared-places focusable"
                        role="tree"
                        tabindex="0"
                        :aria-activedescendant="placeIndex < 0 ? undefined : `shared-place-${placeIndex}`"
                        @keydown="treeKey"
                    >
                        <div
                            role="none"
                            class="places-spacer"
                            :style="{ height: `${treeVirtualizer.getTotalSize()}px` }"
                        >
                            <li
                                v-for="{ v, p } in virtualPlaces"
                                :id="`shared-place-${v.index}`"
                                :key="placeKey(p)"
                                class="place"
                                :class="{ child: p.kind === 'subfolder' }"
                                :style="{ transform: `translateY(${v.start}px)` }"
                                :title="p.kind === 'all' || p.kind === 'individual' ? undefined : p.path"
                                role="treeitem"
                                :aria-selected="placeKey(p) === placeKey(place)"
                                :aria-expanded="p.children.length > 0 ? isOpen(p) : undefined"
                                @click="choosePlace(p)"
                                @contextmenu="choosePlace(p)"
                                @dblclick="p.children.length > 0 && toggle(p)"
                            >
                                <span
                                    v-if="p.children.length > 0"
                                    class="tree-arrow"
                                    @click.stop="toggle(p)"
                                    @dblclick.stop
                                >
                                    <Icon :name="isOpen(p) ? 'CHEVRON_DOWN' : 'CHEVRON_RIGHT'" />
                                </span>
                                <span v-else class="tree-arrow" />
                                <Icon :name="placeIcon(p)" />
                                <span class="place-name ellipsis" dir="ltr">{{ placeName(p) }}</span>
                                <Icon v-if="p.kind === 'incoming'" class="place-lock" name="LOCK" />
                                <span class="spacer" />
                                <span class="muted">{{ count(p.count) }}</span>
                            </li>
                        </div>
                    </ul>
                </ContextMenuTrigger>
                <ContextMenuPortal>
                    <ContextMenuContent class="menu">
                        <ContextMenuItem
                            class="menu-item"
                            :disabled="place.kind === 'all' || place.kind === 'individual'"
                            @select="openPlace"
                        >
                            <Icon name="FOLDER_OPEN" />{{ t('IDS_OPENFOLDER') }}
                        </ContextMenuItem>
                        <!-- Only a folder shared on its own can be unshared: not the locked incoming folder, nor a
                             folder inside a shared one. -->
                        <ContextMenuItem class="menu-item" :disabled="place.kind !== 'folder'" @select="unshare">
                            <Icon name="REMOVE_CIRCLE" />{{ t('IDS_UNSHAREDIR') }}
                        </ContextMenuItem>
                    </ContextMenuContent>
                </ContextMenuPortal>
            </ContextMenuRoot>
            <div class="shared-place">
                <div>
                    <strong class="place-title" dir="ltr">{{
                        place.kind === 'all'
                            ? t('nj.shared.all')
                            : place.kind === 'individual'
                              ? t('nj.shared.individual')
                              : place.path
                    }}</strong>
                    <div class="muted">
                        {{ t('nj.shared.files', inPlace.length, size(inPlaceSize)) }}
                    </div>
                </div>
                <label v-if="place.kind === 'folder'" class="sub-row">
                    <span>{{ t('IDS_SHAREDIRSUB') }}</span>
                    <input
                        type="checkbox"
                        role="switch"
                        class="switch"
                        :checked="place.subdirectories"
                        @change="subfolders(($event.target as HTMLInputElement).checked)"
                    />
                </label>
                <p v-if="place.kind === 'incoming'" class="muted note">{{ t('nj.shared.incomingNote') }}</p>
                <p v-if="place.kind === 'individual'" class="muted note">{{ t('nj.shared.individualNote') }}</p>
            </div>
        </aside>
        <section class="files" @keydown="filesKey">
            <div class="tool-row">
                <label class="field filter">
                    <Icon name="FILTER" />
                    <input
                        id="shared-filter"
                        ref="filterBox"
                        v-model="filter"
                        :placeholder="t('nj.shared.filter')"
                        :aria-label="t('nj.shared.filter')"
                        @keydown.esc="filter = ''"
                    />
                </label>
                <Segments v-model="counter" :items="COUNTERS" :label="t('IDS_SF_TRANSFERRED')" />
                <span class="spacer" />
                <DropdownMenuRoot>
                    <Tip :text="t('IDS_PRIORITY')">
                        <DropdownMenuTrigger
                            ref="priorityTrigger"
                            class="button"
                            :disabled="chosen.length === 0"
                            :aria-label="t('IDS_PRIORITY')"
                        >
                            <Icon name="PRIORITY" /><span class="tool-text">{{ t('IDS_PRIORITY') }}</span
                            ><Icon name="CHEVRON_DOWN" />
                        </DropdownMenuTrigger>
                    </Tip>
                    <DropdownMenuPortal>
                        <DropdownMenuContent class="menu" align="end" :reference="priorityTrigger?.$el">
                            <DropdownMenuItem
                                v-for="p in PRIORITIES"
                                :key="p.value"
                                class="menu-item"
                                @select="prioritize(p.value)"
                            >
                                {{ t(p.key) }}
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenuPortal>
                </DropdownMenuRoot>
                <Tip :text="t('nj.copyLink')">
                    <button
                        class="button icon-only"
                        :disabled="chosen.length === 0"
                        :aria-label="t('nj.copyLink')"
                        @click="copyLinks(false)"
                    >
                        <Icon name="COPY" />
                    </button>
                </Tip>
                <DropdownMenuRoot>
                    <Tip :text="t('IDS_MORE')">
                        <DropdownMenuTrigger
                            ref="moreTrigger"
                            class="button icon-only"
                            :disabled="chosen.length === 0"
                            :aria-label="t('IDS_MORE')"
                        >
                            <Icon name="MORE" />
                        </DropdownMenuTrigger>
                    </Tip>
                    <DropdownMenuPortal>
                        <DropdownMenuContent class="menu" align="end" :reference="moreTrigger?.$el">
                            <!-- The button needs a choice: its items act on one file only. -->
                            <DropdownMenuItem class="menu-item" @select="openFolder">
                                <Icon name="FOLDER_OPEN" />{{ t('IDS_OPENFOLDER') }}
                            </DropdownMenuItem>
                            <DropdownMenuItem class="menu-item" @select="rename">
                                <Icon name="EDIT" />{{ t('IDS_RENAME') }}
                            </DropdownMenuItem>
                            <DropdownMenuItem class="menu-item" @select="comment"
                                ><Icon name="COMMENT" />{{ t('IDS_CMT_ADD') }}</DropdownMenuItem
                            >
                            <DropdownMenuItem class="menu-item" @select="copyLinks(true)"
                                ><Icon name="CODE" />{{ t('IDS_DL_LINK2') }}</DropdownMenuItem
                            >
                            <DropdownMenuItem class="menu-item" @select="creatingCollection = true"
                                ><Icon name="FILE_ARCHIVE" />{{ t('nj.collection.createMenu') }}</DropdownMenuItem
                            >
                            <DropdownMenuItem
                                class="menu-item"
                                :disabled="unshareableChosen.length === 0"
                                @select="unshareFiles"
                            >
                                <Icon name="REMOVE_CIRCLE" />{{ t('IDS_UNSHARE') }}
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenuPortal>
                </DropdownMenuRoot>
            </div>
            <Tip v-if="hashingBanner" :text="hashingBanner">
                <div class="hashing-bar" role="status">
                    <Icon name="HOURGLASS" />
                    <span class="ellipsis" dir="auto">{{ hashingBanner }}</span>
                </div>
            </Tip>
            <DataTable
                v-model:selected="selected"
                name="shared"
                :rows="shown"
                :columns="columns"
                :row-id="(f: SharedFile) => f.hash"
                :label="t('IDS_EM_FILES')"
            >
                <template #empty>
                    <EmptyState icon="SHARED" :text="t('nj.shared.none')">
                        <div class="empty-actions">
                            <button class="button" @click="chooseDirectory">
                                <Icon name="FOLDER_ADD" />{{ t('nj.shared.shareFolder') }}
                            </button>
                            <button class="button" @click="chooseFiles">
                                <Icon name="FILE_ADD" />{{ t('nj.shared.shareFiles') }}
                            </button>
                        </div>
                    </EmptyState>
                </template>
                <template #menu>
                    <ContextMenuItem
                        class="menu-item"
                        :disabled="chosen.length !== 1 || !filesHere(platform)"
                        @select="openFolder"
                    >
                        <Icon name="FOLDER_OPEN" />{{ t('IDS_OPENFOLDER') }}
                    </ContextMenuItem>
                    <ContextMenuItem
                        class="menu-item"
                        :disabled="chosen.length !== 1 || !isMediaFile(chosen[0]!.name)"
                        @select="copyStreamLink('shared', chosen[0]!.hash)"
                    >
                        <Icon name="LINK" />{{ t('nj.preview.copyStreamLink') }}
                    </ContextMenuItem>
                    <ContextMenuItem
                        class="menu-item"
                        :disabled="chosen.length !== 1 || !isMediaFile(chosen[0]!.name)"
                        @select="inspectMedia"
                    >
                        <Icon name="INFO" />{{ t('nj.media.menu') }}
                    </ContextMenuItem>
                    <ContextMenuItem class="menu-item" :disabled="chosen.length !== 1" @select="rename">
                        <Icon name="EDIT" />{{ t('IDS_RENAME') }}
                    </ContextMenuItem>
                    <ContextMenuItem class="menu-item" :disabled="chosen.length < 2" @select="massRenaming = true">
                        <Icon name="EDIT" />{{ t('nj.massRename.menu') }}
                    </ContextMenuItem>
                    <ContextMenuItem class="menu-item" :disabled="chosen.length !== 1" @select="comment"
                        ><Icon name="COMMENT" />{{ t('IDS_CMT_ADD') }}</ContextMenuItem
                    >
                    <ContextMenuItem
                        class="menu-item"
                        :disabled="unshareableChosen.length === 0"
                        @select="unshareFiles"
                    >
                        <Icon name="REMOVE_CIRCLE" />{{ t('IDS_UNSHARE') }}
                    </ContextMenuItem>
                    <ContextMenuSeparator class="menu-separator" />
                    <ContextMenuSub>
                        <ContextMenuSubTrigger class="menu-item" :disabled="chosen.length === 0">
                            <Icon name="PRIORITY" />{{ t('IDS_PRIORITY')
                            }}<Icon class="menu-end" name="CHEVRON_RIGHT" />
                        </ContextMenuSubTrigger>
                        <ContextMenuPortal>
                            <ContextMenuSubContent class="menu">
                                <ContextMenuItem
                                    v-for="p in PRIORITIES"
                                    :key="p.value"
                                    class="menu-item"
                                    @select="prioritize(p.value)"
                                >
                                    {{ t(p.key) }}
                                </ContextMenuItem>
                            </ContextMenuSubContent>
                        </ContextMenuPortal>
                    </ContextMenuSub>
                    <ContextMenuSub>
                        <ContextMenuSubTrigger class="menu-item" :disabled="chosen.length === 0">
                            <Icon name="ARROW_UP" />{{ t('nj.shared.powerShare')
                            }}<Icon class="menu-end" name="CHEVRON_RIGHT" />
                        </ContextMenuSubTrigger>
                        <ContextMenuPortal>
                            <ContextMenuSubContent class="menu">
                                <ContextMenuItem
                                    v-for="m in POWER_SHARE_MODES"
                                    :key="m.value"
                                    class="menu-item"
                                    @select="setPowerShare(m.value)"
                                >
                                    {{ t(m.key) }}
                                </ContextMenuItem>
                            </ContextMenuSubContent>
                        </ContextMenuPortal>
                    </ContextMenuSub>
                    <ContextMenuItem class="menu-item" :disabled="chosen.length === 0" @select="copyLinks(false)">
                        <Icon name="COPY" />{{ t('nj.copyLink') }}
                    </ContextMenuItem>
                    <ContextMenuItem class="menu-item" :disabled="chosen.length === 0" @select="copyLinks(true)">
                        <Icon name="CODE" />{{ t('IDS_DL_LINK2') }}
                    </ContextMenuItem>
                    <ContextMenuSeparator class="menu-separator" />
                    <ContextMenuItem
                        class="menu-item"
                        :disabled="chosen.length === 0"
                        @select="creatingCollection = true"
                    >
                        <Icon name="FILE_ARCHIVE" />{{ t('nj.collection.createMenu') }}
                    </ContextMenuItem>
                    <ContextMenuItem class="menu-item" @select="openingCollection = true">
                        <Icon name="FOLDER_OPEN" />{{ t('nj.collection.openMenu') }}
                    </ContextMenuItem>
                </template>
            </DataTable>
        </section>
        <CommentDialog v-model:open="commenting" :file="commented" :download="false" />
        <CollectionCreateDialog v-model:open="creatingCollection" :files="chosen" />
        <CollectionViewDialog v-model:open="openingCollection" />
        <MassRenameDialog v-model:open="massRenaming" :items="chosen" :all="shared" target="shared" />
        <MediaInfoDialog v-model:open="inspectingMedia" :file="mediaFile" shared />
    </div>
</template>

<style scoped>
.screen {
    display: flex;
    gap: 16px;
    flex: 1;
    min-height: 0;
    min-width: 0;
    padding: 12px 16px;
}

.shared-side {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 0 1 270px;
    min-width: 220px;
    max-width: 300px;
}

.share-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.empty-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
}

.wide {
    width: 100%;
    justify-content: center;
}

.shared-places {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    border: 1px solid var(--color-border-default);
    border-radius: 6px;
    background: var(--color-bg-default);
}

.places-spacer {
    position: relative;
    width: 100%;
}

.place {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 8px;
    cursor: default;
    --nj-icon-color: var(--color-fg-muted);
}

.place.child {
    padding-inline-start: 36px;
}

.place[aria-selected='true'] {
    background: var(--color-accent-muted);
}

.tree-arrow {
    display: inline-flex;
    width: 12px;
    flex: none;
    --nj-icon-size: 12px;
}

.place-name {
    min-width: 0;
}

.place-lock {
    --nj-icon-size: 13px;
}

.spacer {
    flex: 1;
}

.shared-place {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 8px;
    background: var(--color-bg-subtle);
}

.place-title {
    overflow-wrap: anywhere;
}

.sub-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.note {
    margin: 0;
}

.files {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 1;
    min-width: 0;
    min-height: 0;
}

.tool-row {
    display: flex;
    align-items: center;
    gap: 8px;
}

.hashing-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 6px;
    background: var(--color-accent-subtle);
    color: var(--color-fg-default);
    --nj-icon-color: var(--color-fg-muted);
    --nj-icon-size: 16px;
    min-width: 0;
}

.filter {
    flex: 0 1 260px;
    min-width: 140px;
}

/* In a narrow window the Priority button shows only its icons, its name as tooltip. */
.njmule.narrow .tool-text {
    display: none;
}

:deep(.misnamed) {
    display: inline-flex;
    flex: none;
    --nj-icon-size: 16px;
    --nj-icon-color: var(--color-warning-fg);
}

:deep(.name-cell) {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
}

:deep(.file-kind) {
    --nj-icon-color: var(--color-fg-muted);
}

/* A switch: a pill whose knob moves to the end when on. */
.switch {
    appearance: none;
    width: 36px;
    height: 20px;
    flex: none;
    margin: 0;
    border-radius: 10px;
    background: var(--color-border-default);
    position: relative;
    cursor: pointer;
}

.switch::after {
    content: '';
    position: absolute;
    top: 2px;
    inset-inline-start: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--color-bg-default);
    transition: inset-inline-start 0.15s;
}

.switch:checked {
    background: var(--color-accent-emphasis);
}

.switch:checked::after {
    inset-inline-start: 18px;
}
</style>
