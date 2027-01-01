<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, ref, watch } from 'vue';
import { ApiError, answer, api, type Schemas } from '../api/client';
import type { GivenCollection } from '../collections';
import { size } from '../format';
import { t } from '../i18n';
import { categories, downloads, preferences, shared, type Category } from '../model/engine';
import { problem } from '../toasts';
import { actsFirst, kindIcon, kindOf, knownAs } from '../transfers';
import { addLinks } from '../transfers-actions';
import DialogHeader from '../ui/DialogHeader.vue';
import FileIcon from '../ui/FileIcon.vue';
import Icon from '../ui/Icon.vue';
import Tip from '../ui/Tip.vue';

// Opens an `.emulecollection` file, displays its author signature status and file entries, and lets the user queue
// selected files for download (optionally creating a download category named after the collection).

const props = defineProps<{ category?: number; given?: GivenCollection | null }>();
const open = defineModel<boolean>('open', { required: true });

const BY_RULES = -1;
const MAX_CATEGORY_NAME = 64;

type Collection = Schemas['Collection'];

const fileInput = ref<HTMLInputElement | null>(null);
const dragging = ref(false);
const loading = ref(false);
const errorText = ref('');
const collection = ref<Collection | null>(null);
const unticked = ref(new Set<string>());
const createCategory = ref(false);
const chosenCategory = ref(BY_RULES);
const paused = ref(false);
const first = actsFirst();

const downloading = computed(() => new Set(downloads.value.map((d) => d.hash.toUpperCase())));
const sharing = computed(() => new Set(shared.value.map((f) => f.hash.toUpperCase())));

function isShared(hash: string): boolean {
    return sharing.value.has(hash.toUpperCase());
}

const files = computed(() => collection.value?.files ?? []);
const chosen = computed(() => files.value.filter((f) => !isShared(f.hash) && !unticked.value.has(f.hash)));
const total = computed(() =>
    chosen.value.length === 0
        ? ''
        : `${chosen.value.length} · ${size(chosen.value.reduce((sum, f) => sum + f.size, 0))}`,
);

// Opened from outside, the next one given takes the place of the one closed.
watch([open, () => props.given], ([now]) => {
    if (!now) {
        return;
    }
    chosenCategory.value =
        props.category !== undefined && categories.value.some((c) => c.id === props.category)
            ? props.category
            : BY_RULES;
    paused.value = preferences.value['download.addPaused'] === 'true';
    createCategory.value = false;
    errorText.value = '';
    collection.value = null;
    unticked.value = new Set();
    dragging.value = false;
    if (props.given) {
        void inspect(props.given);
    }
});

function bytesToBase64(bytes: Uint8Array): string {
    let binary = '';
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
        binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
    }
    return btoa(binary);
}

async function inspect(given: GivenCollection): Promise<void> {
    loading.value = true;
    errorText.value = '';
    try {
        const body =
            typeof given === 'string'
                ? { path: given }
                : { name: given.name, contentBase64: bytesToBase64(new Uint8Array(await given.arrayBuffer())) };
        const parsed = await answer(api().POST('/collections/inspect', { body }));
        collection.value = parsed;
        const skipped = new Set<string>();
        for (const f of parsed.files) {
            if (isShared(f.hash) || knownAs(f.hash, downloading.value, sharing.value) !== null) {
                skipped.add(f.hash);
            }
        }
        unticked.value = skipped;
    } catch (e) {
        collection.value = null;
        errorText.value = e instanceof ApiError ? e.message : String(e);
    } finally {
        loading.value = false;
    }
}

function onFileChosen(event: Event): void {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file !== undefined) {
        void inspect(file);
    }
}

function onDrop(event: DragEvent): void {
    dragging.value = false;
    const file = event.dataTransfer?.files?.[0];
    if (file !== undefined) {
        void inspect(file);
    }
}

function tick(hash: string, on: boolean): void {
    const next = new Set(unticked.value);
    if (on) {
        next.delete(hash);
    } else {
        next.add(hash);
    }
    unticked.value = next;
}

function selectAll(on: boolean): void {
    if (on) {
        const next = new Set<string>();
        for (const f of files.value) {
            if (isShared(f.hash)) {
                next.add(f.hash);
            }
        }
        unticked.value = next;
    } else {
        unticked.value = new Set(files.value.map((f) => f.hash));
    }
}

async function ensureCollectionCategory(name: string): Promise<number | undefined> {
    const clean = name.trim().slice(0, MAX_CATEGORY_NAME);
    if (clean === '') {
        return undefined;
    }
    const existing = categories.value.find((c) => c.name.toLowerCase() === clean.toLowerCase());
    if (existing !== undefined) {
        return existing.id;
    }
    const nextId = Math.max(0, ...categories.value.map((c) => c.id)) + 1;
    const created: Category = {
        id: nextId,
        name: clean,
        incoming: null,
        comment: '',
        priority: 'auto',
        color: 0,
        patterns: '',
        regex: false,
    };
    const all = [...categories.value, created];
    try {
        categories.value = await answer(
            api().PUT('/categories', {
                body: all.map((c) => ({
                    id: c.id,
                    name: c.name,
                    incoming: c.incoming,
                    comment: c.comment,
                    priority: c.priority,
                    color: c.color ?? 0,
                    patterns: c.patterns ?? '',
                    regex: c.regex ?? false,
                })),
            }),
        );
        return categories.value.find((c) => c.name.toLowerCase() === clean.toLowerCase())?.id ?? nextId;
    } catch (e) {
        problem(e instanceof ApiError ? e.message : String(e));
        return undefined;
    }
}

async function downloadSelected(): Promise<void> {
    const col = collection.value;
    if (col === null || chosen.value.length === 0) {
        return;
    }
    let targetCategory: number | undefined = chosenCategory.value === BY_RULES ? undefined : chosenCategory.value;
    if (createCategory.value) {
        const createdId = await ensureCollectionCategory(col.name);
        if (createdId !== undefined) {
            targetCategory = createdId;
        }
    }
    const links = chosen.value.map((f) => f.link).filter((l) => l !== '');
    open.value = false;
    await addLinks(links.join('\n'), targetCategory, paused.value, false);
}
</script>

<template>
    <DialogRoot v-model:open="open">
        <DialogPortal>
            <DialogOverlay class="scrim" />
            <DialogContent class="dialog collection-view" :aria-describedby="undefined">
                <DialogHeader :title="t('nj.collection.openTitle')" />
                <label for="collection-file-input" class="sr-only">{{ t('nj.collection.chooseFile') }}</label>
                <input
                    id="collection-file-input"
                    ref="fileInput"
                    type="file"
                    accept=".emulecollection,.txt"
                    class="sr-only"
                    @change="onFileChosen"
                />
                <div
                    class="dropzone"
                    :class="{ dragging }"
                    @dragover.prevent="dragging = true"
                    @dragleave.prevent="dragging = false"
                    @drop.prevent="onDrop"
                >
                    <Icon name="FILE_ARCHIVE" />
                    <span>{{ t('nj.collection.dropHint') }}</span>
                    <button class="button" type="button" :disabled="loading" @click="fileInput?.click()">
                        <Icon name="FOLDER_OPEN" />{{ t('nj.collection.chooseFile') }}
                    </button>
                </div>
                <p v-if="errorText" class="error-line" role="alert">
                    <Icon name="ERROR" /><span>{{ errorText }}</span>
                </p>
                <template v-if="collection">
                    <div class="col-header">
                        <div class="col-title">
                            <strong dir="auto">{{ collection.name }}</strong>
                            <span class="muted">
                                {{
                                    collection.textFormat
                                        ? t('nj.collection.formatText')
                                        : t('nj.collection.formatBinary')
                                }}
                                · {{ t('nj.collection.fileCount', collection.files.length) }}
                            </span>
                        </div>
                        <Tip
                            v-if="collection.signature === 'valid'"
                            :text="
                                collection.authorKeyHash
                                    ? `${t('nj.collection.keyFingerprint')}: ${collection.authorKeyHash}`
                                    : t('nj.collection.sigValid')
                            "
                        >
                            <span class="state-chip ok">
                                <Icon name="CHECK_CIRCLE" />
                                {{
                                    t(
                                        'nj.collection.signedBy',
                                        collection.authorName ?? t('nj.collection.unknownAuthor'),
                                    )
                                }}
                            </span>
                        </Tip>
                        <span v-else-if="collection.signature === 'invalid'" class="state-chip bad">
                            <Icon name="WARNING" />{{ t('nj.collection.sigInvalid') }}
                        </span>
                        <span v-else class="state-chip neutral">
                            <Icon name="INFO" />{{ t('nj.collection.sigUnsigned') }}
                        </span>
                    </div>
                    <div class="list-actions">
                        <button class="button flat" type="button" @click="selectAll(true)">
                            {{ t('nj.collection.selectAll') }}
                        </button>
                        <button class="button flat" type="button" @click="selectAll(false)">
                            {{ t('nj.collection.selectNone') }}
                        </button>
                    </div>
                    <div class="links-found">
                        <label v-for="f in files" :key="f.hash" class="link-row">
                            <input
                                type="checkbox"
                                :checked="!isShared(f.hash) && !unticked.has(f.hash)"
                                :disabled="isShared(f.hash)"
                                @change="tick(f.hash, ($event.target as HTMLInputElement).checked)"
                            />
                            <FileIcon :name="f.name" :kind="kindIcon(kindOf(f.name))" />
                            <span class="ellipsis grow" dir="auto">{{ f.name }}</span>
                            <span v-if="knownAs(f.hash, downloading, sharing)" class="state-chip neutral">
                                <Icon name="INFO" />{{ t(knownAs(f.hash, downloading, sharing)!) }}
                            </span>
                            <span class="muted" dir="ltr">{{ size(f.size) }}</span>
                        </label>
                    </div>
                    <label class="option">
                        <input v-model="createCategory" type="checkbox" />
                        {{ t('nj.collection.createCategory', collection.name) }}
                    </label>
                    <label v-if="!createCategory" class="option">
                        {{ t('IDS_CAT') }}
                        <select v-model.number="chosenCategory" class="field">
                            <option :value="BY_RULES">{{ t('nj.transfers.categoryByRules') }}</option>
                            <option :value="0">{{ t('IDS_CAT_UNASSIGN') }}</option>
                            <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.name }}</option>
                        </select>
                    </label>
                    <label class="option">
                        <input v-model="paused" type="checkbox" />
                        {{ t('IDS_ADDNEWFILESPAUSED') }}
                    </label>
                </template>
                <div class="dialog-actions" :class="{ 'first-action': first }">
                    <span class="muted grow" dir="ltr">{{ total }}</span>
                    <DialogClose class="button">{{ t('IDS_CANCEL') }}</DialogClose>
                    <button
                        class="button accent"
                        type="button"
                        :disabled="chosen.length === 0"
                        @click="downloadSelected"
                    >
                        <Icon name="DOWNLOAD" />{{ t('nj.collection.downloadSelected') }}
                    </button>
                </div>
            </DialogContent>
        </DialogPortal>
    </DialogRoot>
</template>

<style scoped>
.collection-view {
    width: min(640px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
}

.dropzone {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    border: 1px dashed var(--color-border-strong, var(--color-border-default));
    border-radius: 8px;
    background: var(--color-bg-subtle);
}

.dropzone.dragging {
    border-color: var(--color-accent);
    background: var(--color-accent-muted);
}

.dropzone span {
    flex: 1;
}

.error-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--color-danger, #c62828);
}

.col-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.col-title {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
}

.list-actions {
    display: flex;
    gap: 6px;
}

.links-found {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 240px;
    overflow-y: auto;
    padding: 6px;
    border: 1px solid var(--color-border-default);
    border-radius: 6px;
    background: var(--color-bg-default);
}

.link-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    border-radius: 4px;
}

.link-row:hover {
    background: var(--color-bg-subtle);
}

.grow {
    flex: 1;
    min-width: 0;
}

.option {
    display: flex;
    align-items: center;
    gap: 8px;
}

.dialog-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 4px;
}

.dialog-actions.first-action {
    flex-direction: row-reverse;
}
</style>
