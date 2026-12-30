<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, ref, shallowRef, watch } from 'vue';
import { ApiError, answer, api, type Schemas } from '../api/client';
import { duration } from '../format';
import { t } from '../i18n';
import DialogHeader from '../ui/DialogHeader.vue';
import Icon from '../ui/Icon.vue';

// Displays extracted container, codec, resolution, duration, bitrate and tag metadata for a shared file or download.

const props = defineProps<{ file: { hash: string; name: string } | null; shared: boolean }>();
const open = defineModel<boolean>('open', { required: true });

type MediaInfo = Schemas['MediaInfo'];

const loading = ref(false);
const errorText = ref('');
const info = shallowRef<MediaInfo | null>(null);

watch(
    () => [open.value, props.file?.hash] as const,
    async ([isOpen, hash]) => {
        if (!isOpen || hash === undefined) {
            return;
        }
        loading.value = true;
        errorText.value = '';
        info.value = null;
        try {
            const path = props.shared ? '/shared/{hash}/media' : '/downloads/{hash}/media';
            info.value = await answer(api().GET(path, { params: { path: { hash } } }));
        } catch (e) {
            errorText.value = e instanceof ApiError ? e.message : String(e);
        } finally {
            loading.value = false;
        }
    },
);

const rows = computed<[string, string][]>(() => {
    const m = info.value;
    if (m === null) {
        return [];
    }
    const out: [string, string][] = [[t('nj.media.container'), m.container.toUpperCase()]];
    if (m.durationSeconds != null) {
        out.push([t('nj.media.duration'), duration(m.durationSeconds)]);
    }
    if (m.bitrateKbps != null) {
        out.push([t('nj.media.bitrate'), `${m.bitrateKbps} kb/s`]);
    }
    if (m.videoCodec || (m.width && m.height)) {
        const parts = [m.videoCodec, m.width && m.height ? `${m.width}×${m.height}` : null].filter(Boolean);
        out.push([t('nj.media.video'), parts.join(' · ')]);
    }
    if (m.audioCodec || m.channels || m.sampleRate) {
        const parts = [
            m.audioCodec,
            m.channels ? `${m.channels} ch` : null,
            m.sampleRate ? `${m.sampleRate} Hz` : null,
        ].filter(Boolean);
        out.push([t('nj.media.audio'), parts.join(' · ')]);
    }
    if (m.title) {
        out.push([t('nj.media.title'), m.title]);
    }
    if (m.artist) {
        out.push([t('nj.media.artist'), m.artist]);
    }
    if (m.album) {
        out.push([t('nj.media.album'), m.album]);
    }
    return out;
});
</script>

<template>
    <DialogRoot v-model:open="open">
        <DialogPortal>
            <DialogOverlay class="scrim" />
            <DialogContent class="dialog media-dialog" :aria-describedby="undefined">
                <DialogHeader :title="t('nj.media.dialogTitle')" />
                <strong v-if="file" class="ellipsis" dir="auto">{{ file.name }}</strong>
                <p v-if="loading" class="muted">{{ t('nj.media.loading') }}</p>
                <p v-else-if="errorText" class="error-line" role="alert">
                    <Icon name="ERROR" /><span>{{ errorText }}</span>
                </p>
                <dl v-else-if="rows.length > 0" class="facts">
                    <template v-for="[label, value] in rows" :key="label">
                        <dt class="muted">{{ label }}</dt>
                        <dd dir="auto">{{ value }}</dd>
                    </template>
                </dl>
                <p v-else class="muted">{{ t('nj.media.none') }}</p>
                <div class="dialog-actions">
                    <DialogClose class="button">{{ t('IDS_FD_CLOSE') }}</DialogClose>
                </div>
            </DialogContent>
        </DialogPortal>
    </DialogRoot>
</template>

<style scoped>
.media-dialog {
    width: min(460px, calc(100vw - 32px));
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.facts {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 14px;
    margin: 0;
}

.facts dt,
.facts dd {
    margin: 0;
}

.error-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--color-danger, #c62828);
}

.dialog-actions {
    display: flex;
    justify-content: flex-end;
    margin-top: 4px;
}
</style>
