<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue';
import { ApiError, answer, api, type Schemas } from '../api/client';
import { filesHere, linesOf } from '../files';
import { size } from '../format';
import { t } from '../i18n';
import type { Platform } from '../platform';
import { message, problem } from '../toasts';
import DialogHeader from '../ui/DialogHeader.vue';
import Icon from '../ui/Icon.vue';

// Imports verified parts from a local file for one incomplete download, or runs a size-first
// LocalCopyScan over local folders, showing live progress with cancellation support.

const props = defineProps<{
    mode: 'file' | 'folder';
    download?: { hash: string; name: string } | null;
    platform: Platform;
}>();
const open = defineModel<boolean>('open', { required: true });

type ImportStatus = Schemas['ImportPartsStatus'];

const pathText = ref('');
const status = shallowRef<ImportStatus | null>(null);
const errorText = ref('');
const starting = ref(false);
let pollTimer: ReturnType<typeof setInterval> | null = null;

const running = computed(() => status.value?.running === true);
// The folders typed, one per line; a single file otherwise.
const paths = computed(() => linesOf(pathText.value));
const canStart = computed(() => !starting.value && !running.value && paths.value.length > 0);

function stopPolling(): void {
    if (pollTimer !== null) {
        clearInterval(pollTimer);
        pollTimer = null;
    }
}

onUnmounted(stopPolling);

async function refreshStatus(): Promise<void> {
    try {
        const snap = await answer(api().GET('/downloads/import-status'));
        status.value = snap;
        if (!snap.running) {
            stopPolling();
            if (snap.error) {
                errorText.value = snap.error;
            } else if (snap.cancelled) {
                message(t('nj.importParts.cancelled'));
            } else if (snap.importedParts > 0) {
                message(t('nj.importParts.done', snap.importedParts, size(snap.importedBytes)));
            }
        }
    } catch {
        stopPolling();
    }
}

function startPolling(): void {
    stopPolling();
    pollTimer = setInterval(() => {
        void refreshStatus();
    }, 350);
}

watch(open, (now) => {
    if (!now) {
        stopPolling();
        return;
    }
    pathText.value = '';
    errorText.value = '';
    status.value = null;
    void answer(api().GET('/downloads/import-status'))
        .then((snap) => {
            if (snap.running) {
                status.value = snap;
                startPolling();
            }
        })
        .catch(() => {
            // Ignore initial poll errors.
        });
});

async function pickPath(): Promise<void> {
    try {
        if (props.mode === 'folder') {
            const chosen = await props.platform.chooseFolder(t('nj.importParts.scanFolderTitle'));
            if (chosen && !paths.value.includes(chosen)) {
                pathText.value = [...paths.value, chosen].join('\n');
            }
        } else {
            const chosen = await props.platform.chooseFiles(t('nj.importParts.importFileTitle'));
            if (chosen && chosen.length > 0) {
                pathText.value = chosen[0]!;
            }
        }
    } catch (e) {
        problem(String(e));
    }
}

async function start(): Promise<void> {
    if (!canStart.value) {
        return;
    }
    starting.value = true;
    errorText.value = '';
    try {
        let snap: ImportStatus;
        if (props.mode === 'file' && props.download) {
            snap = await answer(
                api().POST('/downloads/{hash}/import-parts', {
                    params: { path: { hash: props.download.hash } },
                    body: { path: pathText.value.trim() },
                }),
            );
        } else {
            snap = await answer(
                api().POST('/downloads/scan-local', {
                    body: { paths: paths.value },
                }),
            );
        }
        status.value = snap;
        if (snap.running) {
            startPolling();
        } else if (snap.error) {
            errorText.value = snap.error;
        } else if (snap.importedParts > 0) {
            message(t('nj.importParts.done', snap.importedParts, size(snap.importedBytes)));
        } else {
            message(t('nj.importParts.noneFound'));
        }
    } catch (e) {
        errorText.value = e instanceof ApiError ? e.message : String(e);
    } finally {
        starting.value = false;
    }
}

async function cancel(): Promise<void> {
    try {
        status.value = await answer(api().POST('/downloads/import-cancel'));
    } catch (e) {
        problem(e instanceof ApiError ? e.message : String(e));
    }
}
</script>

<template>
    <DialogRoot v-model:open="open">
        <DialogPortal>
            <DialogOverlay class="scrim" />
            <DialogContent class="dialog import-parts-dialog" :aria-describedby="undefined">
                <DialogHeader
                    :title="mode === 'file' ? t('nj.importParts.importFileTitle') : t('nj.importParts.scanFolderTitle')"
                />
                <p v-if="mode === 'file' && download" class="muted ellipsis" dir="auto">{{ download.name }}</p>
                <p class="muted small">
                    {{ mode === 'file' ? t('nj.importParts.fileHint') : t('nj.importParts.folderHint') }}
                    <template v-if="mode === 'folder'">{{ t('nj.importParts.onePerLine') }}</template>
                </p>
                <div class="path-row">
                    <label for="import-parts-path" class="sr-only">
                        {{ mode === 'file' ? t('nj.importParts.fileLabel') : t('nj.importParts.folderLabel') }}
                    </label>
                    <textarea
                        v-if="mode === 'folder'"
                        id="import-parts-path"
                        v-model="pathText"
                        class="field area grow"
                        rows="3"
                        dir="ltr"
                        :disabled="running"
                        :placeholder="t('nj.importParts.folderLabel')"
                    />
                    <input
                        v-else
                        id="import-parts-path"
                        v-model="pathText"
                        class="field grow"
                        type="text"
                        dir="ltr"
                        :disabled="running"
                        :placeholder="t('nj.importParts.fileLabel')"
                        @keydown.enter.prevent="start"
                    />
                    <button
                        v-if="filesHere(platform)"
                        class="button"
                        type="button"
                        :disabled="running"
                        @click="pickPath"
                    >
                        <Icon name="FOLDER_OPEN" />{{ t('nj.importParts.browse') }}
                    </button>
                </div>
                <p v-if="errorText" class="error-line" role="alert">
                    <Icon name="ERROR" /><span>{{ errorText }}</span>
                </p>
                <div v-if="status" class="progress-box" role="status">
                    <div class="progress-row">
                        <span v-if="status.mode === 'local_scan'">
                            {{
                                t(
                                    'nj.importParts.scanSummary',
                                    status.scannedFiles,
                                    status.candidateFiles,
                                    status.matchedFiles,
                                )
                            }}
                        </span>
                        <span v-else>
                            {{ t('nj.importParts.partSummary', status.scannedParts, status.totalParts) }}
                        </span>
                        <strong dir="ltr">
                            {{ t('nj.importParts.importedSummary', status.importedParts, size(status.importedBytes)) }}
                        </strong>
                    </div>
                </div>
                <div class="dialog-actions">
                    <button v-if="running" class="button" type="button" @click="cancel">
                        <Icon name="STOP" />{{ t('IDS_CANCEL') }}
                    </button>
                    <DialogClose v-else class="button">{{ t('IDS_FD_CLOSE') }}</DialogClose>
                    <button class="button accent" type="button" :disabled="!canStart" @click="start">
                        <Icon name="IMPORT" />{{
                            mode === 'file' ? t('nj.importParts.importAction') : t('nj.importParts.scanAction')
                        }}
                    </button>
                </div>
            </DialogContent>
        </DialogPortal>
    </DialogRoot>
</template>

<style scoped>
.import-parts-dialog {
    width: min(560px, calc(100vw - 32px));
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

.path-row {
    display: flex;
    align-items: center;
    gap: 8px;
}

.grow {
    flex: 1;
    min-width: 0;
}

.area {
    height: auto;
    padding: 6px 8px;
    resize: vertical;
}

.error-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--color-danger, #c62828);
}

.progress-box {
    padding: 10px 12px;
    border-radius: 6px;
    background: var(--color-bg-subtle);
}

.progress-row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 8px;
}

.dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
}
</style>
