<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, ref, shallowRef, watch } from 'vue';
import { ApiError, answer, api, type Schemas } from '../api/client';
import { answerOrder, onWindows } from '../ask';
import { folderPick } from '../folder-picker';
import { t } from '../i18n';
import { parentOf } from '../shared';
import DialogHeader from '../ui/DialogHeader.vue';
import Icon from '../ui/Icon.vue';
import Tip from '../ui/Tip.vue';

// A folder chooser on the engine's computer: lists subfolders through GET /folders/browse so that a browser (Docker,
// NAS, headless) or a remote desktop window can pick folders without typing every path by hand.

type Entry = Schemas['FolderEntry'];

const currentPath = ref('');
const parentPath = ref<string | null>(null);
const typedPath = ref('');
const entries = shallowRef<Entry[]>([]);
const loading = ref(false);
const errorText = ref('');
let requestId = 0;

const open = computed({
    get: () => folderPick.value !== null,
    set: (show) => {
        if (!show) {
            folderPick.value?.answer(null);
        }
    },
});

const order = answerOrder(onWindows());
const canChoose = computed(() => currentPath.value !== '' && !loading.value && errorText.value === '');

async function load(path: string, fallbackToRoot: boolean): Promise<void> {
    const id = ++requestId;
    loading.value = true;
    errorText.value = '';
    try {
        const listing = await answer(api().GET('/folders/browse', { params: { query: path === '' ? {} : { path } } }));
        if (id !== requestId) {
            return;
        }
        currentPath.value = listing.path;
        parentPath.value = listing.parent;
        typedPath.value = listing.path;
        entries.value = listing.entries;
    } catch (e) {
        if (id !== requestId) {
            return;
        }
        if (fallbackToRoot && path !== '' && e instanceof ApiError && (e.status === 404 || e.status === 400)) {
            const up = parentOf(path);
            await load(up === path ? '' : up, true);
            return;
        }
        errorText.value = (e as Error).message;
        if (currentPath.value === '') {
            entries.value = [];
        }
    } finally {
        if (id === requestId) {
            loading.value = false;
        }
    }
}

watch(folderPick, (pick) => {
    if (pick !== null) {
        currentPath.value = '';
        parentPath.value = null;
        typedPath.value = pick.initial?.trim() ?? '';
        entries.value = [];
        errorText.value = '';
        void load(typedPath.value, true);
    }
});

function goUp(): void {
    if (parentPath.value !== null) {
        void load(parentPath.value, false);
    }
}

function goTyped(): void {
    void load(typedPath.value.trim(), false);
}

function choose(): void {
    if (canChoose.value) {
        folderPick.value?.answer(currentPath.value);
    }
}

function cancel(): void {
    folderPick.value?.answer(null);
}
</script>

<template>
    <DialogRoot v-model:open="open">
        <DialogPortal>
            <DialogOverlay class="scrim" />
            <DialogContent
                v-if="folderPick"
                class="dialog folder-dialog"
                :aria-describedby="undefined"
                @escape-key-down.prevent="cancel"
            >
                <DialogHeader :title="folderPick.title" />
                <div class="nav-row">
                    <Tip :text="t('nj.folders.up')">
                        <button
                            type="button"
                            class="button icon-only"
                            :disabled="parentPath === null || loading"
                            :aria-label="t('nj.folders.up')"
                            @click="goUp"
                        >
                            <Icon name="ARROW_UP" />
                        </button>
                    </Tip>
                    <input
                        v-model="typedPath"
                        class="field grow"
                        dir="ltr"
                        spellcheck="false"
                        autocomplete="off"
                        :placeholder="t('nj.folders.roots')"
                        :aria-label="t('nj.shared.folder')"
                        @keydown.enter.prevent="goTyped"
                    />
                    <button type="button" class="button" :disabled="loading" @click="goTyped">
                        {{ t('nj.folders.go') }}
                    </button>
                </div>
                <div v-if="errorText" class="error-bar" role="alert">
                    <Icon name="WARNING" /><span>{{ errorText }}</span>
                </div>
                <div class="entries focusable" role="listbox" :aria-label="t('nj.shared.folder')">
                    <div v-if="loading && entries.length === 0" class="state muted">
                        <Icon name="HOURGLASS" /><span>{{ t('nj.import.working') }}</span>
                    </div>
                    <div v-else-if="!loading && entries.length === 0" class="state muted">
                        {{ t('nj.folders.empty') }}
                    </div>
                    <button
                        v-for="entry in entries"
                        :key="entry.path"
                        type="button"
                        role="option"
                        :aria-selected="false"
                        class="entry"
                        @click="load(entry.path, false)"
                    >
                        <Icon name="FOLDER_OPEN" />
                        <span class="ellipsis" dir="ltr">{{ entry.name }}</span>
                    </button>
                </div>
                <div class="dialog-buttons">
                    <span class="current-path ellipsis muted" dir="ltr">{{
                        currentPath || t('nj.folders.roots')
                    }}</span>
                    <template v-for="side in order" :key="side">
                        <button
                            v-if="side === 'yes'"
                            type="button"
                            class="button accent"
                            :disabled="!canChoose"
                            @click="choose"
                        >
                            {{ t('nj.folders.choose') }}
                        </button>
                        <button v-else type="button" class="button" @click="cancel">
                            {{ t('IDS_CANCEL') }}
                        </button>
                    </template>
                </div>
            </DialogContent>
        </DialogPortal>
    </DialogRoot>
</template>

<style scoped>
.folder-dialog {
    width: min(540px, calc(100vw - 32px));
    max-height: min(560px, calc(100vh - 32px));
    display: flex;
    flex-direction: column;
    gap: 12px;
}

.nav-row {
    display: flex;
    align-items: center;
    gap: 8px;
}

.grow {
    flex: 1;
    min-width: 0;
}

.entries {
    flex: 1;
    min-height: 220px;
    max-height: 340px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--color-border-default);
    border-radius: 6px;
    background: var(--color-bg-default);
}

.entry {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 10px;
    border: 0;
    background: transparent;
    color: var(--color-fg-default);
    text-align: start;
    cursor: pointer;
    --nj-icon-color: var(--color-fg-muted);
}

.entry:hover,
.entry:focus-visible {
    background: var(--color-accent-muted);
}

.state {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px 12px;
}

.error-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--color-danger-subtle);
    color: var(--color-danger-fg);
    --nj-icon-color: var(--color-danger-fg);
}

.current-path {
    flex: 1;
    min-width: 0;
    font-size: 0.9em;
}
</style>
