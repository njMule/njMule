<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, nextTick, ref, watch } from 'vue';
import { ApiError, answer, api } from '../api/client';
import { size } from '../format';
import { t } from '../i18n';
import { message, problem } from '../toasts';
import { actsFirst, kindIcon, kindOf } from '../transfers';
import DialogHeader from '../ui/DialogHeader.vue';
import FileIcon from '../ui/FileIcon.vue';
import Icon from '../ui/Icon.vue';

// Creates an `.emulecollection` file from selected shared files or downloads, in binary (optionally RSA-signed) or
// plain-text format, saving to the incoming folder and/or triggering a browser download.

export interface CollectionSourceFile {
    hash: string;
    name: string;
    size: number;
}

const props = defineProps<{ files: CollectionSourceFile[] }>();
const open = defineModel<boolean>('open', { required: true });

const name = ref('');
const textFormat = ref(false);
const sign = ref(true);
const saveToIncoming = ref(true);
const downloadCopy = ref(true);
const saving = ref(false);
const nameBox = ref<HTMLInputElement | null>(null);
const first = actsFirst();

const totalSize = computed(() => props.files.reduce((sum, f) => sum + f.size, 0));
const canCreate = computed(() => name.value.trim() !== '' && props.files.length > 0 && !saving.value);

function defaultName(list: CollectionSourceFile[]): string {
    const firstFile = list[0]?.name ?? '';
    const dot = firstFile.lastIndexOf('.');
    return dot > 0 ? firstFile.slice(0, dot) : firstFile;
}

watch(open, async (now) => {
    if (!now) {
        return;
    }
    name.value = defaultName(props.files);
    textFormat.value = false;
    sign.value = true;
    saveToIncoming.value = true;
    downloadCopy.value = true;
    saving.value = false;
    await nextTick();
    nameBox.value?.focus();
    nameBox.value?.select();
});

function triggerDownload(fileName: string, contentBase64: string): void {
    const binary = atob(contentBase64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
        bytes[i] = binary.charCodeAt(i);
    }
    const blob = new Blob([bytes], { type: 'application/octet-stream' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = fileName;
    anchor.click();
    URL.revokeObjectURL(url);
}

async function create(): Promise<void> {
    if (!canCreate.value) {
        return;
    }
    saving.value = true;
    try {
        const created = await answer(
            api().POST('/collections/create', {
                body: {
                    name: name.value.trim(),
                    hashes: props.files.map((f) => f.hash),
                    textFormat: textFormat.value,
                    sign: !textFormat.value && sign.value,
                    saveToIncoming: saveToIncoming.value,
                },
            }),
        );
        if (downloadCopy.value) {
            triggerDownload(created.fileName, created.contentBase64);
        }
        open.value = false;
        message(
            created.savedPath
                ? t('nj.collection.createdSaved', created.fileName, created.fileCount)
                : t('nj.collection.created', created.fileName, created.fileCount),
        );
    } catch (e) {
        problem(e instanceof ApiError ? e.message : String(e));
    } finally {
        saving.value = false;
    }
}
</script>

<template>
    <DialogRoot v-model:open="open">
        <DialogPortal>
            <DialogOverlay class="scrim" />
            <DialogContent class="dialog collection-create" :aria-describedby="undefined">
                <DialogHeader :title="t('nj.collection.createTitle')" />
                <label class="field-group">
                    <span class="field-label">{{ t('nj.collection.nameLabel') }}</span>
                    <input
                        ref="nameBox"
                        v-model="name"
                        class="field"
                        type="text"
                        :placeholder="t('nj.collection.namePlaceholder')"
                        @keydown.enter.prevent="create"
                    />
                </label>
                <div class="links-found">
                    <div v-for="f in files" :key="f.hash" class="link-row">
                        <FileIcon :name="f.name" :kind="kindIcon(kindOf(f.name))" />
                        <span class="ellipsis grow" dir="auto">{{ f.name }}</span>
                        <span class="muted" dir="ltr">{{ size(f.size) }}</span>
                    </div>
                </div>
                <label class="option">
                    <input v-model="textFormat" type="checkbox" />
                    {{ t('nj.collection.useTextFormat') }}
                </label>
                <label class="option">
                    <input v-model="sign" type="checkbox" :disabled="textFormat" />
                    {{ t('nj.collection.signOption') }}
                </label>
                <label class="option">
                    <input v-model="saveToIncoming" type="checkbox" />
                    {{ t('nj.collection.saveIncoming') }}
                </label>
                <label class="option">
                    <input v-model="downloadCopy" type="checkbox" />
                    {{ t('nj.collection.downloadCopy') }}
                </label>
                <div class="dialog-actions" :class="{ 'first-action': first }">
                    <span class="muted grow" dir="ltr">
                        {{ t('nj.collection.fileCount', files.length) }} · {{ size(totalSize) }}
                    </span>
                    <DialogClose class="button">{{ t('IDS_CANCEL') }}</DialogClose>
                    <button class="button accent" type="button" :disabled="!canCreate" @click="create">
                        <Icon name="SAVE" />{{ t('nj.collection.createAction') }}
                    </button>
                </div>
            </DialogContent>
        </DialogPortal>
    </DialogRoot>
</template>

<style scoped>
.collection-create {
    width: min(560px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.field-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.links-found {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 200px;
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
