<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { PopoverArrow, PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui';
import { onMounted, ref, shallowRef } from 'vue';
import { answer, api, type Schemas } from '../api/client';
import { t } from '../i18n';
import { problem } from '../toasts';
import Icon from '../ui/Icon.vue';
import Tip from '../ui/Tip.vue';

// What the user's Sonarr and Radarr miss, to search for with a click.

const emit = defineEmits<{ search: [query: string] }>();

const PROGRAMS: Record<Schemas['ArrProgram'], string> = { sonarr: 'Sonarr', radarr: 'Radarr' };

const open = ref(false);
const loading = ref(false);
const wanted = shallowRef<Schemas['ArrWanted'] | null>(null);
const trigger = ref<InstanceType<typeof PopoverTrigger> | null>(null);

async function read(again: boolean): Promise<void> {
    loading.value = true;
    try {
        wanted.value = await answer(again ? api().POST('/arr/wanted') : api().GET('/arr/wanted'));
    } catch (e) {
        problem((e as Error).message);
    } finally {
        loading.value = false;
    }
}

function opened(now: boolean): void {
    if (now) {
        void read(false);
    }
}

function pick(query: string): void {
    open.value = false;
    emit('search', query);
}

onMounted(() => void read(false));
</script>

<template>
    <PopoverRoot v-model:open="open" @update:open="opened">
        <Tip :text="t('nj.wanted.title')">
            <PopoverTrigger
                ref="trigger"
                type="button"
                class="button"
                :aria-label="`${t('nj.wanted.title')}: ${wanted?.wanted.length ?? 0}`"
            >
                <Icon :name="(wanted?.problems.length ?? 0) > 0 ? 'WARNING' : 'LIST_ADD'" />{{
                    wanted?.wanted.length ?? 0
                }}
            </PopoverTrigger>
        </Tip>
        <PopoverPortal>
            <PopoverContent
                class="menu wanted-searches"
                align="end"
                :side-offset="2"
                :reference="trigger?.$el"
                :aria-label="t('nj.wanted.title')"
            >
                <PopoverArrow class="popover-arrow" :width="24" :height="12" />
                <div class="head">
                    <strong>{{ t('nj.wanted.title') }}</strong>
                    <button type="button" class="button flat small" :disabled="loading" @click="read(true)">
                        <Icon name="REFRESH" />{{ t('IDS_SF_RELOAD') }}
                    </button>
                </div>
                <p v-for="p in wanted?.problems ?? []" :key="p.source" class="error-line" role="alert">
                    <Icon name="WARNING" /><span>{{ t('nj.wanted.problem', PROGRAMS[p.source], p.message) }}</span>
                </p>
                <p v-if="wanted !== null && wanted.wanted.length === 0 && wanted.problems.length === 0" class="muted">
                    {{ t('nj.wanted.none') }}
                </p>
                <ul v-else class="wanted">
                    <li v-for="w in wanted?.wanted ?? []" :key="`${w.source} ${w.query}`">
                        <button type="button" class="menu-item" @click="pick(w.query)">
                            <Icon name="SEARCH" /><span class="ellipsis query" dir="auto">{{ w.query }}</span>
                            <span class="muted">{{ PROGRAMS[w.source] }}</span>
                        </button>
                    </li>
                </ul>
            </PopoverContent>
        </PopoverPortal>
    </PopoverRoot>
</template>

<style scoped>
:deep(.wanted-searches) {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: min(440px, calc(100vw - 32px));
    padding: 16px;
}

.head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
}

.wanted {
    max-height: 320px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
}

.wanted .menu-item {
    width: 100%;
    border: 0;
    background: transparent;
    text-align: start;
}

.wanted .menu-item:hover,
.wanted .menu-item:focus-visible {
    background: var(--color-bg-subtle);
}

.query {
    flex: 1;
    min-width: 0;
}
</style>
