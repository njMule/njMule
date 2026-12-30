<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, reactive, ref, watch } from 'vue';
import { ApiError, answer, api } from '../api/client';
import { t } from '../i18n';
import { buildMassRenamePlan, defaultMassRenameOptions, type MassRenameOptions, type RenameItem } from '../mass-rename';
import { message, problem } from '../toasts';
import { actsFirst } from '../transfers';
import DialogHeader from '../ui/DialogHeader.vue';
import Icon from '../ui/Icon.vue';

// Batch renames multiple shared files or downloads with live before/after preview and collision detection.

const props = defineProps<{ items: RenameItem[]; target: 'shared' | 'downloads' }>();
const open = defineModel<boolean>('open', { required: true });

const options = reactive<MassRenameOptions>(defaultMassRenameOptions());
const applying = ref(false);
const first = actsFirst();

watch(open, (now) => {
    if (now) {
        Object.assign(options, defaultMassRenameOptions());
        applying.value = false;
    }
});

const plan = computed(() => buildMassRenamePlan(props.items, options));
const canApply = computed(
    () => !applying.value && plan.value.error === null && !plan.value.hasCollisions && plan.value.changedCount > 0,
);

async function apply(): Promise<void> {
    if (!canApply.value) {
        return;
    }
    applying.value = true;
    let renamed = 0;
    try {
        for (const row of plan.value.rows) {
            if (!row.changed) {
                continue;
            }
            const path = props.target === 'shared' ? '/shared/{hash}/name' : '/downloads/{hash}/name';
            await answer(
                api().PUT(path, {
                    params: { path: { hash: row.hash } },
                    body: { name: row.after },
                }),
            );
            renamed += 1;
        }
        open.value = false;
        message(t('nj.massRename.done', renamed));
    } catch (e) {
        problem(e instanceof ApiError ? e.message : String(e));
    } finally {
        applying.value = false;
    }
}
</script>

<template>
    <DialogRoot v-model:open="open">
        <DialogPortal>
            <DialogOverlay class="scrim" />
            <DialogContent class="dialog mass-rename-dialog" :aria-describedby="undefined">
                <DialogHeader :title="t('nj.massRename.title')" />
                <div class="grid-2">
                    <label class="field-group" for="mr-find">
                        <span class="field-label">{{ t('nj.massRename.find') }}</span>
                        <input id="mr-find" v-model="options.find" class="field" type="text" />
                    </label>
                    <label class="field-group" for="mr-replace">
                        <span class="field-label">{{ t('nj.massRename.replace') }}</span>
                        <input id="mr-replace" v-model="options.replace" class="field" type="text" />
                    </label>
                    <label class="field-group" for="mr-prefix">
                        <span class="field-label">{{ t('nj.massRename.prefix') }}</span>
                        <input id="mr-prefix" v-model="options.prefix" class="field" type="text" />
                    </label>
                    <label class="field-group" for="mr-suffix">
                        <span class="field-label">{{ t('nj.massRename.suffix') }}</span>
                        <input id="mr-suffix" v-model="options.suffix" class="field" type="text" />
                    </label>
                </div>
                <div class="checks-row">
                    <label class="option" for="mr-regex">
                        <input id="mr-regex" v-model="options.useRegex" type="checkbox" />
                        {{ t('nj.massRename.regex') }}
                    </label>
                    <label class="option" for="mr-ci">
                        <input id="mr-ci" v-model="options.caseInsensitive" type="checkbox" />
                        {{ t('nj.massRename.caseInsensitive') }}
                    </label>
                    <label class="option" for="mr-clean">
                        <input id="mr-clean" v-model="options.cleanSeparators" type="checkbox" />
                        {{ t('nj.massRename.cleanSeparators') }}
                    </label>
                </div>
                <div class="grid-3">
                    <label class="field-group" for="mr-case">
                        <span class="field-label">{{ t('nj.massRename.case') }}</span>
                        <select id="mr-case" v-model="options.caseMode" class="field">
                            <option value="unchanged">{{ t('nj.massRename.caseUnchanged') }}</option>
                            <option value="lower">{{ t('nj.massRename.caseLower') }}</option>
                            <option value="upper">{{ t('nj.massRename.caseUpper') }}</option>
                            <option value="title">{{ t('nj.massRename.caseTitle') }}</option>
                        </select>
                    </label>
                    <label class="field-group" for="mr-num-pos">
                        <span class="field-label">{{ t('nj.massRename.numbering') }}</span>
                        <select id="mr-num-pos" v-model="options.numberPosition" class="field">
                            <option value="none">{{ t('nj.massRename.numNone') }}</option>
                            <option value="prefix">{{ t('nj.massRename.numPrefix') }}</option>
                            <option value="suffix">{{ t('nj.massRename.numSuffix') }}</option>
                        </select>
                    </label>
                    <label class="field-group" for="mr-num-start">
                        <span class="field-label">{{ t('nj.massRename.numStart') }}</span>
                        <input
                            id="mr-num-start"
                            v-model.number="options.numberStart"
                            class="field"
                            type="number"
                            :disabled="options.numberPosition === 'none'"
                        />
                    </label>
                </div>
                <p v-if="plan.error" class="error-line" role="alert">
                    <Icon name="ERROR" /><span>{{ plan.error }}</span>
                </p>
                <p v-else-if="plan.hasCollisions" class="error-line" role="alert">
                    <Icon name="WARNING" /><span>{{ t('nj.massRename.collisionWarning') }}</span>
                </p>
                <div class="preview-list">
                    <div
                        v-for="row in plan.rows"
                        :key="row.hash"
                        class="preview-row"
                        :class="{ collision: row.collision }"
                    >
                        <span class="ellipsis muted" dir="auto">{{ row.before }}</span>
                        <Icon name="ARROW_FORWARD" />
                        <strong class="ellipsis" dir="auto">{{ row.after }}</strong>
                    </div>
                </div>
                <div class="dialog-actions" :class="{ 'first-action': first }">
                    <span class="muted grow">{{
                        t('nj.massRename.changedCount', plan.changedCount, plan.rows.length)
                    }}</span>
                    <DialogClose class="button">{{ t('IDS_CANCEL') }}</DialogClose>
                    <button class="button accent" type="button" :disabled="!canApply" @click="apply">
                        <Icon name="EDIT" />{{ t('nj.massRename.apply') }}
                    </button>
                </div>
            </DialogContent>
        </DialogPortal>
    </DialogRoot>
</template>

<style scoped>
.mass-rename-dialog {
    width: min(680px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.grid-2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
}

.grid-3 {
    display: grid;
    grid-template-columns: 1fr 1fr 120px;
    gap: 8px;
}

.field-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.checks-row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
}

.option {
    display: flex;
    align-items: center;
    gap: 6px;
}

.error-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--color-danger, #c62828);
}

.preview-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 220px;
    overflow-y: auto;
    padding: 6px;
    border: 1px solid var(--color-border-default);
    border-radius: 6px;
    background: var(--color-bg-default);
}

.preview-row {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    border-radius: 4px;
}

.preview-row.collision {
    background: var(--color-danger-subtle, rgba(198, 40, 40, 0.12));
}

.grow {
    flex: 1;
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
