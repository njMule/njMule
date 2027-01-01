<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import {
    ContextMenuContent,
    ContextMenuItem,
    ContextMenuPortal,
    ContextMenuRoot,
    ContextMenuTrigger,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuSub,
    DropdownMenuSubContent,
    DropdownMenuSubTrigger,
    DropdownMenuTrigger,
} from 'reka-ui';
import { computed, ref, shallowRef, watch } from 'vue';
import { ApiError, answer, api, type Schemas } from '../../api/client';
import { CONFIDENCE_META, confidenceReasonsText, isFlagged } from '../../confidence';
import ClientFilesDialog from '../../dialogs/ClientFilesDialog.vue';
import { filesHere, isMediaFile, preview } from '../../files';
import { duration, percent, rate, size } from '../../format';
import { t } from '../../i18n';
import { mediaRows } from '../../media';
import { categories, folders, preferences, sources, type Download, type Source } from '../../model/engine';
import { withShortcutKey } from '../../places';
import type { Platform } from '../../platform';
import { guest } from '../../role';
import { useSimilar } from '../../similar';
import { message, problem } from '../../toasts';
import {
    headActions,
    kindIcon,
    partCount,
    partsHad,
    priorityKey,
    rating,
    remaining,
    shown,
    sourceDot,
    sourceNames,
    sourceShown,
    SOURCE_STATES,
    STATES,
    stateNote,
    withoutColon,
    type HeadAction,
    type Shown,
} from '../../transfers';
import {
    askCancel,
    askSource,
    categorize,
    cleanName,
    copyLinks,
    each,
    prioritize,
    rename,
    swapSource,
} from '../../transfers-actions';
import EmptyState from '../../ui/EmptyState.vue';
import FileIcon from '../../ui/FileIcon.vue';
import Icon from '../../ui/Icon.vue';
import PartBar from '../../ui/PartBar.vue';
import SimilarFiles from '../../ui/SimilarFiles.vue';
import Tip from '../../ui/Tip.vue';
import Country from './Country.vue';

// The details of the download chosen, under the list: what it is, how far it got and its parts drawn large with what
// each colour means, what to do now; beside them, in tabs, its sources, the facts the columns leave out, the names its
// sources give it, to rename it by, and what others said of it. A guest sees it all and can only copy the links.

const props = defineProps<{ chosen: Download[]; platform: Platform }>();
const emit = defineEmits<{ close: []; comment: [download: Download] }>();

type Tab = 'sources' | 'facts' | 'names' | 'comments' | 'archive';
type Comment = Schemas['Comment'];
type ArchiveListing = Schemas['ArchiveListing'];

const TABS: { tab: Tab; key: string }[] = [
    { tab: 'sources', key: 'IDS_DL_SOURCES' },
    { tab: 'facts', key: 'IDS_DETAILS' },
    { tab: 'names', key: 'IDS_SOURCENAMES' },
    { tab: 'comments', key: 'IDS_COMMENT' },
    { tab: 'archive', key: 'nj.archive.tab' },
];
const ACTIONS: Record<HeadAction, { key: string; icon: 'PAUSE' | 'PLAY' | 'STOP' | 'PERSON_ADD' | 'FOLDER_OPEN' }> = {
    pause: { key: 'IDS_DL_PAUSE', icon: 'PAUSE' },
    resume: { key: 'IDS_DL_RESUME', icon: 'PLAY' },
    stop: { key: 'IDS_DL_STOP', icon: 'STOP' },
    addSource: { key: 'IDS_ADDSRCMANUALLY', icon: 'PERSON_ADD' },
    openIncoming: { key: 'IDS_OPENINC', icon: 'FOLDER_OPEN' },
};
const PRIORITIES: { value: Download['priority']; key: string }[] = [
    { value: 'low', key: 'IDS_PRIOLOW' },
    { value: 'normal', key: 'IDS_PRIONORMAL' },
    { value: 'high', key: 'IDS_PRIOHIGH' },
    { value: 'auto', key: 'IDS_PRIOAUTO' },
];
const RUNNING: Shown[] = ['downloading', 'waiting', 'noSources'];
// Within the minute the engine keeps the part of a file asked for first in turn.
const ARCHIVE_AGAIN_MS = 15_000;
const NO_PARTS: Schemas['PartMap'] = { size: 0, missing: [], requested: [], sources: [] };
// The characters of a long name kept whole at its end, its extension among them: the name is cut in its middle.
const NAME_END = 12;

const tab = ref<Tab>('sources');
const parts = shallowRef<Schemas['PartMap'] | null>(null);
const comments = shallowRef<Comment[] | null>(null);
const archive = shallowRef<ArchiveListing | null>(null);
const archiveLoading = ref(false);
const archiveError = ref('');
const recoveringArchive = ref(false);
const mediaInfo = shallowRef<Schemas['MediaInfo'] | null>(null);
const pickedSource = ref<string | null>(null);
const pickedName = ref<string | null>(null);
const newName = ref('');
const head = ref<HTMLElement | null>(null);
const moreTrigger = ref<InstanceType<typeof DropdownMenuTrigger> | null>(null);
const browsing = ref(false);
const browsed = ref<{ address: string; name: string } | null>(null);
// The download the new name is for: it is reset only when another one is shown, not as the figures move.
let renaming = '';

const one = computed(() => (props.chosen.length === 1 ? props.chosen[0]! : null));
const state = computed(() => (one.value === null ? null : shown(one.value)));
const note = computed(() => (state.value === null ? null : stateNote(state.value)));
const confidenceWarning = computed(() => {
    const d = one.value;
    if (d === null || !isFlagged(d.confidence)) {
        return null;
    }
    return {
        danger: d.confidence === 'fake',
        text: confidenceReasonsText(d.confidence, d.confidenceReasons, d.containerVerdict, false, t)
            .split('\n')
            .join(' · '),
    };
});
const itsSources = computed(() => (one.value === null ? [] : sources.value.filter((s) => s.file === one.value!.hash)));
const names = computed(() => (one.value === null ? [] : sourceNames(sources.value, one.value.hash)));
// A finished download has its file already.
const renamable = computed(() => !guest && one.value !== null && one.value.status !== 'complete');

function sourceKey(s: Source): string {
    return `${s.file}/${s.address}`;
}

const picked = computed(() => itsSources.value.find((s) => sourceKey(s) === pickedSource.value) ?? null);

function categoryName(id: number): string {
    return categories.value.find((c) => c.id === id)?.name ?? '';
}

function remainingText(d: Download): string {
    return remaining(d) < 0 ? '—' : duration(remaining(d));
}

const nameEnd = computed(() => {
    const name = one.value?.name ?? '';
    return name.slice(name.length - Math.min(NAME_END, Math.floor(name.length / 2)));
});
const nameStart = computed(() =>
    (one.value?.name ?? '').slice(0, (one.value?.name.length ?? 0) - nameEnd.value.length),
);

const meta = computed(() => {
    const d = one.value!;
    const category = categoryName(d.category);
    return [size(d.size), ...(category === '' ? [] : [category]), t(priorityKey(d))].join(' · ');
});

const rateLine = computed(() => {
    const d = one.value!;
    return state.value === 'downloading'
        ? `↓ ${rate(d.bytesPerSecond)} · ${remainingText(d)}`
        : t(STATES[state.value!].key);
});

const had = computed(() =>
    one.value === null ? 0 : partsHad(one.value, parts.value?.size ? parts.value.missing : null),
);

const facts = computed(() => {
    const d = one.value!;
    const share = percent(d.completed, d.size);
    return [
        [withoutColon(t('nj.transfers.status')), t(STATES[state.value!].key)],
        [withoutColon(t('IDS_FD_SIZE')), size(d.size)],
        [withoutColon(t('IDS_FD_COMPSIZE')), `${size(d.completed)} (${share})`],
        [withoutColon(t('IDS_FD_PARTS')), `${had.value} / ${partCount(d.size)}`],
        [withoutColon(t('IDS_FD_DATARATE')), rate(d.bytesPerSecond)],
        [withoutColon(t('IDS_DL_SOURCES')), String(d.sources)],
        [withoutColon(t('IDS_TRANSFERRING')), String(d.transferring)],
        [withoutColon(t('IDS_PRIORITY')), t(priorityKey(d))],
        [withoutColon(t('IDS_CAT')), categoryName(d.category)],
        [withoutColon(t('IDS_DL_REMAINS')), remainingText(d)],
        ...(d.confidence === undefined
            ? []
            : [[withoutColon(t('nj.confidence.column')), t(CONFIDENCE_META[d.confidence].key)]]),
        ...mediaFacts.value,
    ];
});

const similar = useSimilar(() => one.value);

const mediaFacts = computed<[string, string][]>(() => mediaRows(mediaInfo.value, t));

function count(tab: Tab): number | null {
    switch (tab) {
        case 'sources':
            return itsSources.value.length;
        case 'names':
            return names.value.length;
        case 'comments':
            return comments.value?.length ?? null;
        case 'archive':
            return archive.value?.entries.length ?? null;
        default:
            return null;
    }
}

// The map of parts, read again with each second's news of the download.
watch(
    () => [one.value?.hash, one.value?.completed],
    async () => {
        const d = one.value;
        if (d === null) {
            parts.value = null;
            return;
        }
        try {
            parts.value = (
                await answer(api().GET('/downloads/{hash}/parts', { params: { path: { hash: d.hash } } }))
            ).parts;
        } catch {
            parts.value = null;
        }
    },
    { immediate: true },
);

// Another download: its comments are asked for once, its name is the new name to start from.
watch(
    () => one.value?.hash,
    async (hash) => {
        pickedSource.value = null;
        pickedName.value = null;
        comments.value = null;
        archive.value = null;
        archiveError.value = '';
        mediaInfo.value = null;
        if (hash === undefined) {
            return;
        }
        if (tab.value === 'archive') {
            void loadArchive(hash);
        }
        if (hash !== renaming) {
            renaming = hash;
            newName.value = one.value!.name;
        }
        if (isMediaFile(one.value!.name)) {
            void answer(api().GET('/downloads/{hash}/media', { params: { path: { hash } } }))
                .then((found) => {
                    if (one.value?.hash === hash) {
                        mediaInfo.value = found;
                    }
                })
                .catch(() => {
                    // Not a media container or not readable yet.
                });
        }
        try {
            const found = await answer(api().GET('/downloads/{hash}/comments', { params: { path: { hash } } }));
            if (one.value?.hash === hash) {
                comments.value = found;
            }
        } catch {
            // None to show.
        }
    },
    { immediate: true },
);

async function act(action: HeadAction): Promise<void> {
    const d = one.value;
    if (d === null) {
        return;
    }
    switch (action) {
        case 'pause':
        case 'resume':
        case 'stop':
            await each(`/downloads/{hash}/${action}`, [d]);
            break;
        case 'addSource':
            await askSource(d);
            break;
        case 'openIncoming':
            await openIncoming();
            break;
    }
}

// Where finished downloads go, in the system's file manager.
async function openIncoming(): Promise<void> {
    const folder = folders.value.incoming;
    if (folder && !(await props.platform.openFolder(folder))) {
        problem(folder);
    }
}

async function copyHash(hash: string): Promise<void> {
    try {
        await navigator.clipboard.writeText(hash);
    } catch (e) {
        problem((e as Error).message);
    }
}

// The arrows go through the sources as through a list.
function sourceKeys(e: KeyboardEvent): void {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') {
        return;
    }
    const keys = itsSources.value.map(sourceKey);
    const at = keys.indexOf(pickedSource.value ?? '');
    const next = keys[Math.max(0, Math.min(keys.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))];
    if (next !== undefined) {
        pickedSource.value = next;
    }
    e.preventDefault();
}

function viewFiles(): void {
    const s = picked.value;
    if (s !== null) {
        browsed.value = { address: s.address, name: s.nick ?? s.address };
        browsing.value = true;
    }
}

// What a source sent while it sends, else its place in a queue.
function sourceFigure(s: Source): string {
    if (s.state === 'downloading') {
        return size(s.received);
    }
    return s.queueRank > 0 ? `${t('nj.transfers.queueRank')} ${s.queueRank}` : '';
}

function takeOver(name: string | null): void {
    if (name !== null && renamable.value) {
        newName.value = name;
    }
}

async function cleanUp(): Promise<void> {
    newName.value = await cleanName(newName.value);
}

async function renameShown(): Promise<void> {
    const name = newName.value.trim();
    if (one.value !== null && name !== '') {
        await rename(one.value, name);
    }
}

const canRecoverArchive = computed(() => {
    const kind = archive.value?.kind;
    return !guest && (kind === 'zip' || kind === 'tar' || kind === 'rar' || kind === 'iso');
});

async function loadArchive(hash: string): Promise<void> {
    archiveLoading.value = true;
    archiveError.value = '';
    try {
        const result = await answer(api().GET('/downloads/{hash}/archive', { params: { path: { hash } } }));
        if (one.value?.hash === hash) {
            archive.value = result;
        }
    } catch (e) {
        if (one.value?.hash === hash) {
            archive.value = null;
            archiveError.value = e instanceof ApiError ? e.message : String(e);
        }
    } finally {
        archiveLoading.value = false;
    }
}

watch(tab, (now) => {
    if (now === 'archive' && one.value !== null && archive.value === null && !archiveLoading.value) {
        void loadArchive(one.value.hash);
    }
});

// What tells that part of the list of an archive's files is still to come, downloaded before the rest or not.
const archiveWaits = computed(() => {
    if ((archive.value?.needs.length ?? 0) === 0) {
        return null;
    }
    const first = !guest && state.value !== null && RUNNING.includes(state.value);
    return first && preferences.value['download.seeking'] === 'true'
        ? 'nj.archive.listFirst'
        : 'nj.archive.listMissing';
});

// The list grows as what it waits for comes, and asking for it keeps that first in turn.
watch([tab, archive], (_now, _before, onCleanup) => {
    if (tab.value === 'archive' && archiveWaits.value !== null) {
        const timer = setTimeout(() => {
            if (one.value !== null) {
                void loadArchive(one.value.hash);
            }
        }, ARCHIVE_AGAIN_MS);
        onCleanup(() => clearTimeout(timer));
    }
});

async function recoverArchiveCopy(): Promise<void> {
    const d = one.value;
    if (d === null || recoveringArchive.value) {
        return;
    }
    recoveringArchive.value = true;
    try {
        const report = await answer(
            api().POST('/downloads/{hash}/archive/recover', { params: { path: { hash: d.hash } } }),
        );
        message(t('nj.archive.recovered', report.fileName, report.recoveredEntries));
    } catch (e) {
        problem(e instanceof ApiError ? e.message : String(e));
    } finally {
        recoveringArchive.value = false;
    }
}

// The padding of the head and the borders of the details, around what the head holds.
const HEAD_FRAME = 2 * 12 + 2;

/** How tall the details must be to show the download's head, its buttons included. */
function neededHeight(): number {
    return head.value === null ? 0 : head.value.offsetHeight + HEAD_FRAME;
}

defineExpose({ neededHeight });
</script>

<template>
    <section class="download-details">
        <p v-if="chosen.length === 0" class="details-none">{{ t('nj.details.none') }}</p>
        <div v-else-if="one === null" class="details-many">
            <strong class="details-name">{{ t('nj.details.chosen', chosen.length) }}</strong>
            <div class="buttons">
                <template v-if="!guest">
                    <button class="button" @click="each('/downloads/{hash}/pause', chosen)">
                        <Icon name="PAUSE" />{{ t('IDS_DL_PAUSE') }}
                    </button>
                    <button class="button" @click="each('/downloads/{hash}/resume', chosen)">
                        <Icon name="PLAY" />{{ t('IDS_DL_RESUME') }}
                    </button>
                    <button class="button" @click="each('/downloads/{hash}/stop', chosen)">
                        <Icon name="STOP" />{{ t('IDS_DL_STOP') }}
                    </button>
                    <button class="button" @click="askCancel(chosen)">
                        <Icon name="DELETE" />{{ t('nj.transfers.cancelMany') }}
                    </button>
                </template>
                <button class="button" @click="copyLinks(chosen)"><Icon name="COPY" />{{ t('nj.copyLink') }}</button>
            </div>
        </div>
        <template v-else>
            <div class="details-head">
                <div ref="head" class="head-inner">
                    <div class="top">
                        <span class="kind-box"><Icon :name="kindIcon(one.kind)" /></span>
                        <div class="title">
                            <Tip :text="one.name">
                                <strong class="details-name" dir="auto"
                                    ><span class="name-start">{{ nameStart }}</span
                                    ><span class="name-end">{{ nameEnd }}</span></strong
                                >
                            </Tip>
                            <span class="details-meta">{{ meta }}</span>
                        </div>
                    </div>
                    <div class="progress">
                        <span class="details-percent display">{{ percent(one.completed, one.size) }}</span>
                        <span class="figures">
                            <span>{{ t('nj.details.doneOf', size(one.completed), size(one.size)) }}</span>
                            <span>{{ rateLine }}</span>
                        </span>
                    </div>
                    <PartBar
                        :parts="parts ?? NO_PARTS"
                        :completed="one.completed"
                        :text="`${percent(one.completed, one.size)}, ${had}/${partCount(one.size)}`"
                    />
                    <p v-if="note" class="details-note" :class="note.problem ? 'danger' : 'warning'">
                        <Icon :name="note.problem ? 'ERROR' : 'WARNING'" /><span>{{ t(note.key) }}</span>
                    </p>
                    <p
                        v-if="confidenceWarning"
                        class="details-note"
                        :class="confidenceWarning.danger ? 'danger' : 'warning'"
                    >
                        <Icon :name="confidenceWarning.danger ? 'ERROR' : 'WARNING'" /><span>{{
                            confidenceWarning.text
                        }}</span>
                    </p>
                    <div class="action-row">
                        <div class="to-do">
                            <template v-if="!guest">
                                <button
                                    v-for="a in headActions(state!)"
                                    :key="a"
                                    class="button"
                                    :disabled="a === 'openIncoming' && !filesHere(platform)"
                                    @click="act(a)"
                                >
                                    <Icon :name="ACTIONS[a].icon" />{{ t(ACTIONS[a].key) }}
                                </button>
                            </template>
                        </div>
                        <Tip :text="`${t('nj.copyLink')}  ${withShortcutKey('C')}`">
                            <button class="button icon-only" :aria-label="t('nj.copyLink')" @click="copyLinks([one])">
                                <Icon name="COPY" />
                            </button>
                        </Tip>
                        <!-- All it holds changes the download: not for a guest. -->
                        <DropdownMenuRoot v-if="!guest">
                            <Tip :text="t('IDS_MORE')">
                                <DropdownMenuTrigger
                                    ref="moreTrigger"
                                    class="button icon-only"
                                    :aria-label="t('IDS_MORE')"
                                >
                                    <Icon name="MORE" />
                                </DropdownMenuTrigger>
                            </Tip>
                            <DropdownMenuPortal>
                                <DropdownMenuContent class="menu" align="end" :reference="moreTrigger?.$el">
                                    <DropdownMenuItem
                                        class="menu-item"
                                        :disabled="!filesHere(platform)"
                                        @select="preview(platform, one.hash)"
                                    >
                                        <Icon name="PREVIEW" />{{ t('IDS_DL_PREVIEW') }}
                                    </DropdownMenuItem>
                                    <DropdownMenuItem class="menu-item" @select="emit('comment', one)">
                                        <Icon name="COMMENT" />{{ t('IDS_CMT_ADD') }}
                                    </DropdownMenuItem>
                                    <DropdownMenuSub>
                                        <DropdownMenuSubTrigger class="menu-item">
                                            <Icon name="PRIORITY" />{{ t('IDS_PRIORITY')
                                            }}<Icon class="menu-end" name="CHEVRON_RIGHT" />
                                        </DropdownMenuSubTrigger>
                                        <DropdownMenuPortal>
                                            <DropdownMenuSubContent class="menu">
                                                <DropdownMenuItem
                                                    v-for="p in PRIORITIES"
                                                    :key="p.value"
                                                    class="menu-item"
                                                    @select="prioritize([one], p.value)"
                                                >
                                                    {{ t(p.key) }}
                                                </DropdownMenuItem>
                                            </DropdownMenuSubContent>
                                        </DropdownMenuPortal>
                                    </DropdownMenuSub>
                                    <DropdownMenuSub>
                                        <DropdownMenuSubTrigger class="menu-item">
                                            <Icon name="LABEL" />{{ t('IDS_CAT')
                                            }}<Icon class="menu-end" name="CHEVRON_RIGHT" />
                                        </DropdownMenuSubTrigger>
                                        <DropdownMenuPortal>
                                            <DropdownMenuSubContent class="menu">
                                                <DropdownMenuItem class="menu-item" @select="categorize([one], 0)">
                                                    {{ t('IDS_CAT_UNASSIGN') }}
                                                </DropdownMenuItem>
                                                <DropdownMenuItem
                                                    v-for="c in categories"
                                                    :key="c.id"
                                                    class="menu-item"
                                                    @select="categorize([one], c.id)"
                                                >
                                                    <span
                                                        class="category-dot"
                                                        :class="c.color ? `cat-${c.color}` : ''"
                                                    />{{ c.name }}
                                                </DropdownMenuItem>
                                            </DropdownMenuSubContent>
                                        </DropdownMenuPortal>
                                    </DropdownMenuSub>
                                    <DropdownMenuItem
                                        class="menu-item"
                                        :disabled="one.status === 'complete'"
                                        @select="askSource(one)"
                                    >
                                        <Icon name="PERSON_ADD" />{{ t('IDS_ADDSRCMANUALLY') }}
                                    </DropdownMenuItem>
                                    <DropdownMenuSeparator class="menu-separator" />
                                    <DropdownMenuItem class="menu-item danger-item" @select="askCancel([one])">
                                        <Icon name="DELETE" />{{ t('nj.transfers.cancelOne') }}
                                    </DropdownMenuItem>
                                </DropdownMenuContent>
                            </DropdownMenuPortal>
                        </DropdownMenuRoot>
                    </div>
                </div>
            </div>
            <div class="tabbed">
                <div class="details-tabs">
                    <div class="tab-row" role="tablist">
                        <button
                            v-for="item in TABS"
                            :key="item.tab"
                            class="tab"
                            role="tab"
                            :aria-selected="tab === item.tab"
                            @click="tab = item.tab"
                        >
                            {{ t(item.key)
                            }}<span v-if="count(item.tab) !== null" class="chip-count">{{ count(item.tab) }}</span>
                        </button>
                    </div>
                    <Tip :text="t('IDS_FD_CLOSE')">
                        <button class="button flat icon-only" :aria-label="t('IDS_FD_CLOSE')" @click="emit('close')">
                            <Icon name="CLOSE" />
                        </button>
                    </Tip>
                </div>
                <ContextMenuRoot v-if="tab === 'sources'">
                    <ContextMenuTrigger as-child>
                        <div
                            class="source-list"
                            role="listbox"
                            tabindex="0"
                            :aria-label="t('IDS_DL_SOURCES')"
                            @keydown="sourceKeys"
                        >
                            <!-- A complete download needs no sources: nothing to ask for them. -->
                            <EmptyState
                                v-if="itsSources.length === 0 && one.status === 'complete'"
                                icon="CHECK_CIRCLE"
                                :text="t('nj.transfers.completeSources')"
                            />
                            <EmptyState
                                v-else-if="itsSources.length === 0"
                                icon="NO_SOURCES"
                                :text="t('nj.transfers.noSources')"
                            >
                                <button v-if="!guest" class="button" @click="askSource(one)">
                                    <Icon name="PERSON_ADD" />{{ t('IDS_ADDSRCMANUALLY') }}
                                </button>
                            </EmptyState>
                            <Tip
                                v-for="s in itsSources"
                                :key="sourceKey(s)"
                                :text="
                                    s.state === 'a4af' && s.askedForName !== ''
                                        ? `${t('nj.transfers.askedFor')}: ${s.askedForName}`
                                        : ''
                                "
                            >
                                <div
                                    class="source-item"
                                    role="option"
                                    :aria-selected="pickedSource === sourceKey(s)"
                                    @click="pickedSource = sourceKey(s)"
                                    @contextmenu="pickedSource = sourceKey(s)"
                                >
                                    <span class="who">
                                        <span v-if="s.country" class="small muted"><Country :code="s.country" /></span>
                                        <strong class="ellipsis" dir="auto">{{ s.nick ?? s.address }}</strong>
                                        <span class="small muted ellipsis" dir="ltr">{{ s.software }}</span>
                                    </span>
                                    <span class="figure" dir="ltr">{{ sourceFigure(s) }}</span>
                                    <span class="small muted state">
                                        <span class="source-dot" :class="sourceDot(sourceShown(s))">{{
                                            sourceDot(sourceShown(s)) === 'unknown' ? '?' : ''
                                        }}</span>{{ t(SOURCE_STATES[sourceShown(s)]) }}
                                    </span>
                                    <span class="thin-bar has">
                                        <span
                                            class="thin-bar-fill accent"
                                            :style="{
                                                width: `${s.partCount === 0 ? 0 : (s.parts * 100) / s.partCount}%`,
                                                display: 'block',
                                            }"
                                        />
                                    </span>
                                </div>
                            </Tip>
                        </div>
                    </ContextMenuTrigger>
                    <ContextMenuPortal>
                        <ContextMenuContent class="menu">
                            <ContextMenuItem class="menu-item" :disabled="guest || picked === null" @select="viewFiles">
                                <Icon name="FOLDER_OPEN" />{{ t('IDS_VIEWFILES') }}
                            </ContextMenuItem>
                            <ContextMenuItem
                                class="menu-item"
                                :disabled="guest || picked === null || picked.state !== 'a4af'"
                                @select="swapSource(picked!.file, picked!.address)"
                            >
                                <Icon name="SWAP" />{{ t('nj.a4af.swapToThis') }}
                            </ContextMenuItem>
                        </ContextMenuContent>
                    </ContextMenuPortal>
                </ContextMenuRoot>
                <div v-else-if="tab === 'facts'" class="details-page">
                    <dl class="facts">
                        <template v-for="[name, value] in facts" :key="name">
                            <dt class="muted">{{ name }}</dt>
                            <dd dir="auto">{{ value }}</dd>
                        </template>
                    </dl>
                    <span class="muted">{{ withoutColon(t('IDS_FD_HASH')) }}</span>
                    <div class="row">
                        <span class="field grow"
                            ><input class="hash" readonly :value="one.hash" dir="ltr" :aria-label="t('IDS_FD_HASH')"
                        /></span>
                        <Tip :text="t('IDS_COPY')">
                            <button
                                class="button flat icon-only"
                                :aria-label="t('IDS_COPY')"
                                @click="copyHash(one.hash)"
                            >
                                <Icon name="COPY" />
                            </button>
                        </Tip>
                    </div>
                    <template v-if="similar.length > 0">
                        <span class="muted">{{ t('nj.similar.title') }}</span>
                        <SimilarFiles :files="similar" />
                    </template>
                </div>
                <div v-else-if="tab === 'names'" class="details-page">
                    <div class="names" role="grid" :aria-label="t('IDS_SOURCENAMES')">
                        <div class="names-head" role="row">
                            <span role="columnheader">{{ t('IDS_DL_FILENAME') }}</span>
                            <span role="columnheader" class="count">{{ t('IDS_DL_SOURCES') }}</span>
                        </div>
                        <div class="names-body">
                            <div
                                v-for="n in names"
                                :key="n.name"
                                class="names-row"
                                role="row"
                                :aria-selected="pickedName === n.name"
                                @click="pickedName = n.name"
                                @dblclick="takeOver(n.name)"
                            >
                                <span class="name-cell" role="gridcell"
                                    ><FileIcon :name="n.name" /><span class="ellipsis" dir="auto">{{
                                        n.name
                                    }}</span></span
                                >
                                <span class="count" role="gridcell">{{ n.sources }}</span>
                            </div>
                        </div>
                    </div>
                    <span class="field"
                        ><input v-model="newName" :disabled="!renamable" :aria-label="t('IDS_RENAME')" dir="auto"
                    /></span>
                    <div class="buttons">
                        <button class="button" :disabled="!renamable" @click="takeOver(pickedName)">
                            <Icon name="ALIGN_BOTTOM" />{{ t('IDS_TAKEOVER') }}
                        </button>
                        <button class="button" :disabled="!renamable" @click="cleanUp">
                            <Icon name="CLEAN" />{{ t('IDS_CLEANUP') }}
                        </button>
                        <button class="button" :disabled="!renamable" @click="renameShown">
                            <Icon name="EDIT" />{{ t('IDS_RENAME') }}
                        </button>
                    </div>
                </div>
                <div v-else-if="tab === 'comments'" class="details-page">
                    <ul class="comment-list">
                        <li v-if="(comments ?? []).length === 0" class="muted">{{ t('IDS_CMT_NONE') }}</li>
                        <li v-for="(c, i) in comments ?? []" :key="i">
                            <span class="comment-head">
                                <strong dir="auto">{{ c.who }}</strong>
                                <span v-if="c.rating > 0" class="state-chip" :class="rating(c.rating).tone"
                                    ><Icon name="STAR" />{{ t(rating(c.rating).key) }}</span
                                >
                            </span>
                            <span class="small muted" dir="auto">{{ c.text }}</span>
                        </li>
                    </ul>
                    <div v-if="!guest">
                        <button class="button" @click="emit('comment', one)">
                            <Icon name="COMMENT" />{{ t('IDS_CMT_ADD') }}
                        </button>
                    </div>
                </div>
                <div v-else class="details-page">
                    <div class="buttons">
                        <button class="button" type="button" :disabled="archiveLoading" @click="loadArchive(one.hash)">
                            <Icon name="REFRESH" />{{ t('nj.archive.refresh') }}
                        </button>
                        <button
                            v-if="!guest"
                            class="button"
                            type="button"
                            :disabled="!canRecoverArchive || recoveringArchive"
                            @click="recoverArchiveCopy"
                        >
                            <Icon name="FILE_ARCHIVE" />{{ t('nj.archive.recover') }}
                        </button>
                        <span v-if="archive && archive.kind !== 'unknown'" class="state-chip neutral">
                            <Icon name="FILE_ARCHIVE" />{{ archive.kind.toUpperCase() }}
                        </span>
                    </div>
                    <p v-if="archiveError" class="details-note danger">
                        <Icon name="ERROR" /><span>{{ archiveError }}</span>
                    </p>
                    <p v-else-if="archive?.note && !archiveWaits && !archive.headersEncrypted" class="muted small">
                        {{ archive.note }}
                    </p>
                    <p v-if="archive?.headersEncrypted" class="details-note warning">
                        <Icon name="LOCK" /><span>{{ t('nj.archive.namesEncrypted') }}</span>
                    </p>
                    <p v-else-if="archiveWaits" class="details-note warning">
                        <Icon name="HOURGLASS" /><span>{{ t(archiveWaits) }}</span>
                    </p>
                    <div
                        v-if="archive && archive.entries.length > 0"
                        class="names"
                        role="grid"
                        :aria-label="t('nj.archive.tab')"
                    >
                        <div class="names-head" role="row">
                            <span role="columnheader">{{ t('IDS_DL_FILENAME') }}</span>
                            <span role="columnheader" class="count">{{ t('IDS_DL_SIZE') }}</span>
                        </div>
                        <div class="names-body">
                            <div
                                v-for="(entry, idx) in archive.entries"
                                :key="`${entry.name}-${idx}`"
                                class="names-row"
                                role="row"
                            >
                                <span class="name-cell" role="gridcell">
                                    <Icon v-if="entry.isDirectory" name="FOLDER_OPEN" />
                                    <FileIcon v-else :name="entry.name" />
                                    <span class="ellipsis" dir="auto">{{ entry.name }}</span>
                                    <span v-if="entry.encrypted" class="state-chip neutral">
                                        <Icon name="LOCK" />{{ t('nj.archive.encrypted') }}
                                    </span>
                                    <span v-if="!entry.complete" class="state-chip neutral">
                                        <Icon name="HOURGLASS" />{{ t('nj.archive.partial') }}
                                    </span>
                                </span>
                                <span class="count" role="gridcell" dir="ltr">
                                    {{ entry.isDirectory ? '—' : size(entry.size) }}
                                </span>
                            </div>
                        </div>
                    </div>
                    <p
                        v-else-if="!archiveLoading && !archiveError && !archiveWaits && !archive?.headersEncrypted"
                        class="muted"
                    >
                        {{ t('nj.archive.empty') }}
                    </p>
                </div>
            </div>
        </template>
        <ClientFilesDialog v-model:open="browsing" :client="browsed" />
    </section>
</template>

<style scoped>
.download-details {
    display: flex;
    flex: none;
    min-height: 0;
    border: 1px solid var(--color-border-muted);
    border-radius: 8px;
    background: var(--color-bg-default);
    overflow: hidden;
}

.details-none {
    margin: 0;
    padding: 16px;
    color: var(--color-fg-muted);
}

.details-many {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px 16px 16px;
}

.buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
}

/* What the download is, beside its tabs: wide enough for most names on one line and the legend on two. */
.details-head {
    flex: none;
    width: 440px;
    padding: 12px 16px;
    border-inline-end: 1px solid var(--color-border-muted);
    overflow-y: auto;
}

.head-inner {
    display: flex;
    flex-direction: column;
    gap: 8px;
}

.top {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    min-width: 0;
}

.kind-box {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 8px;
    background: var(--color-bg-subtle);
    --nj-icon-size: 20px;
    --nj-icon-color: var(--color-fg-muted);
}

.title {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
}

/* One line, cut in its middle so that the end of the name shows; whole in its tooltip. */
.details-name {
    display: flex;
    min-width: 0;
    font-size: 1.05em;
    white-space: nowrap;
}

.name-start {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
}

.name-end {
    flex: none;
}

.details-meta,
.figures {
    color: var(--color-fg-muted);
    font-size: 0.92em;
}

.progress {
    display: flex;
    align-items: flex-end;
    gap: 12px;
}

.details-percent {
    font-size: 2.15em;
    font-weight: bold;
    line-height: 1;
    direction: ltr;
}

.figures {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    margin-inline-start: auto;
}

/* A state that wants the user: a pastel note of its tone, the words in the theme's colour. */
.details-note {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 0;
    padding: 8px 10px;
    border: 1px solid transparent;
    border-radius: 6px;
    font-size: 0.92em;
    --nj-icon-size: 16px;
}

.details-note.warning {
    background: var(--color-warning-subtle);
    border-color: var(--color-warning-muted);
    --nj-icon-color: var(--color-warning-fg);
}

.details-note.danger {
    background: var(--color-danger-subtle);
    border-color: var(--color-danger-muted);
    --nj-icon-color: var(--color-danger-fg);
}

.action-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
}

.to-do {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    flex: 1;
    min-width: 0;
}

.tabbed {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
}

/* The tabs, underlined rather than drawn as tabs, and at the end of their row the button that closes the details. */
.details-tabs {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 16px;
    border-bottom: 1px solid var(--color-border-muted);
}

.tab-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0 14px;
    flex: 1;
}

.tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 10px 2px 8px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--color-fg-muted);
    font: inherit;
    cursor: pointer;
}

.tab:hover {
    color: var(--color-fg-default);
}

.tab[aria-selected='true'] {
    color: var(--color-fg-default);
    border-bottom-color: var(--color-accent-emphasis);
    font-weight: bold;
}

.chip-count {
    color: var(--color-fg-muted);
    font-size: 0.9em;
    font-weight: normal;
}

.small {
    font-size: 0.92em;
}

.source-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
}

.source-list:focus-visible {
    outline: 2px solid var(--color-accent-emphasis);
    outline-offset: -2px;
}

/* A source in two lines: who it is and what it sent or its place in a queue; what it does and how much it has. */
.source-item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 3px 12px;
    align-items: center;
    padding: 8px 16px;
    border-bottom: 1px solid var(--color-border-muted);
}

.source-item[aria-selected='true'] {
    background: var(--color-accent-muted);
}

.who,
.state {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
}

.state {
    align-items: center;
}

.figure {
    justify-self: end;
    font-weight: bold;
    font-size: 0.92em;
}

.has {
    flex: none;
    width: 96px;
}

.details-page {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 1;
    min-height: 0;
    padding: 12px 16px 16px;
    overflow-y: auto;
}

.facts {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 16px;
    margin: 0;
}

.facts dt {
    white-space: nowrap;
}

.facts dd {
    margin: 0;
    min-width: 0;
    overflow-wrap: anywhere;
}

.row {
    display: flex;
    align-items: center;
    gap: 6px;
}

.grow {
    flex: 1;
    min-width: 0;
}

.hash {
    font-family: monospace;
    font-size: 0.9em;
}

.names {
    display: flex;
    flex-direction: column;
    flex: none;
    height: 150px;
    min-height: 90px;
    border: 1px solid var(--color-border-default);
    border-radius: 6px;
    overflow: hidden;
}

.names-head,
.names-row {
    display: flex;
    gap: 8px;
    padding: 0 8px;
}

.names-head {
    height: 30px;
    align-items: center;
    background: var(--color-bg-subtle);
    border-bottom: 1px solid var(--color-border-default);
    font-weight: bold;
}

.names-body {
    flex: 1;
    overflow-y: auto;
}

.names-row {
    height: 28px;
    align-items: center;
    border-bottom: 1px solid var(--color-border-muted);
    cursor: default;
}

.names-row[aria-selected='true'] {
    background: var(--color-accent-muted);
}

.names-head > :first-child,
.names-row > :first-child {
    flex: 1;
    min-width: 0;
}

.count {
    flex: none;
    width: 90px;
    text-align: end;
}

.comment-list {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
}

.comment-list li {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 0;
    border-bottom: 1px solid var(--color-border-muted);
}

.comment-head {
    display: flex;
    align-items: center;
    gap: 8px;
}

/* Cancelling is red: what was downloaded goes. */
.danger-item {
    color: var(--color-danger-fg);
    --nj-icon-color: var(--color-danger-fg);
}

/* A name the sources gave beside the icon of its kind, taking the room the count leaves. */
.names-row .name-cell {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    min-width: 0;
}
</style>
