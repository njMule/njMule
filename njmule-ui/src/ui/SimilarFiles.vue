<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { size } from '../format';
import { t } from '../i18n';
import type { SimilarFile } from '../similar';
import FileIcon from './FileIcon.vue';
import Icon from './Icon.vue';

// The downloads and shared files named like another, the most alike first.

defineProps<{ files: SimilarFile[] }>();
</script>

<template>
    <ul class="similar-files" :aria-label="t('nj.similar.title')">
        <li v-for="file in files" :key="file.hash">
            <FileIcon :name="file.name" />
            <span class="ellipsis name" dir="auto">{{ file.name }}</span>
            <span class="muted">{{ size(file.size) }}</span>
            <span v-if="file.source === 'shared'" class="state-chip success">
                <Icon name="SHARED" />{{ t('IDS_SHARED') }}
            </span>
            <span v-else class="state-chip accent"><Icon name="DOWNLOAD" />{{ t('IDS_DOWNLOADING') }}</span>
        </li>
    </ul>
</template>

<style scoped>
.similar-files {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
}

.similar-files li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
}

.name {
    flex: 1;
    min-width: 0;
}
</style>
