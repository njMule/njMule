<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot } from 'reka-ui';
import { computed, nextTick, reactive, ref, useTemplateRef, watch } from 'vue';
import { ApiError, answer, api } from '../api/client';
import { t } from '../i18n';
import {
    type Align,
    buildMassRenamePlan,
    defaultMassRenameOptions,
    editTogether,
    insertColumn,
    maskOf,
    type MassRenameOptions,
    type RenameItem,
    stemsOf,
} from '../mass-rename';
import { message, problem } from '../toasts';
import { actsFirst } from '../transfers';
import DialogHeader from '../ui/DialogHeader.vue';
import Icon from '../ui/Icon.vue';

// Batch renames multiple shared files or downloads with live before/after preview and collision detection. One line
// edits all the names together, then the rules apply to them.

const props = defineProps<{ items: RenameItem[]; all: RenameItem[]; target: 'shared' | 'downloads' }>();
const open = defineModel<boolean>('open', { required: true });

const options = reactive<MassRenameOptions>(defaultMassRenameOptions());
const applying = ref(false);
const first = actsFirst();

const align = ref<Align>('start');
const stems = ref<string[]>([]);
const maskField = useTemplateRef<HTMLInputElement>('maskField');
const mask = computed(() => maskOf(stems.value, align.value));

watch(open, (now) => {
    if (now) {
        Object.assign(options, defaultMassRenameOptions());
        align.value = 'start';
        stems.value = stemsOf(props.items);
        applying.value = false;
    }
});

const others = computed(() => {
    const chosen = new Set(props.items.map((item) => item.hash));
    return props.all.filter((item) => !chosen.has(item.hash));
});
const plan = computed(() => buildMassRenamePlan(props.items, options, stems.value, others.value));
const canApply = computed(
    () => !applying.value && plan.value.error === null && !plan.value.hasCollisions && plan.value.changedCount > 0,
);

function change(next: string[], caret: number): void {
    stems.value = next;
    void nextTick(() => maskField.value?.setSelectionRange(caret, caret));
}

function maskTyped(e: Event): void {
    const field = e.target as HTMLInputElement;
    const caret = field.selectionStart ?? field.value.length;
    const before = mask.value;
    const typed = field.value;
    change(editTogether(stems.value, before, typed, align.value), caret);
    // What was typed may leave the line as it was, which would not be written again.
    field.value = mask.value;
}

// Several lines go one to each name; a single one is typed into all of them.
function maskPasted(e: ClipboardEvent): void {
    const text = e.clipboardData?.getData('text/plain') ?? '';
    if (/\n./.test(text)) {
        e.preventDefault();
        putColumn(text);
    }
}

function putColumn(text: string): void {
    const lines = text.replace(/\r?\n$/, '').split(/\r?\n/);
    const field = maskField.value;
    const from = field?.selectionStart ?? 0;
    const to = field?.selectionEnd ?? from;
    const line = mask.value;
    const without = line.slice(0, from) + line.slice(to);
    const cleared = editTogether(stems.value, line, without, align.value);
    change(insertColumn(cleared, lines, without, [...line.slice(0, from)].length, align.value), from);
}

async function pasteColumn(): Promise<void> {
    try {
        putColumn(await navigator.clipboard.readText());
    } catch (e) {
        problem(String(e));
    }
}

const edited = computed(() => stemsOf(props.items).some((stem, row) => stem !== stems.value[row]));

// A page without a secure address may not read the clipboard: pasting into the line does the same.
const readsClipboard = typeof navigator !== 'undefined' && navigator.clipboard?.readText !== undefined;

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
                <div class="field-group">
                    <label class="field-label" for="mr-mask">{{ t('nj.massRename.together') }}</label>
                    <div class="mask-row">
                        <input
                            id="mr-mask"
                            ref="maskField"
                            class="field grow mask"
                            type="text"
                            dir="ltr"
                            spellcheck="false"
                            autocomplete="off"
                            aria-describedby="mr-mask-hint"
                            :value="mask"
                            @input="maskTyped"
                            @paste="maskPasted"
                        />
                        <select v-model="align" class="field" :aria-label="t('nj.massRename.align')">
                            <option value="start">{{ t('nj.massRename.alignStart') }}</option>
                            <option value="end">{{ t('nj.massRename.alignEnd') }}</option>
                        </select>
                        <button v-if="readsClipboard" class="button" type="button" @click="pasteColumn">
                            <Icon name="PASTE" />{{ t('nj.massRename.pasteColumn') }}
                        </button>
                        <button class="button" type="button" :disabled="!edited" @click="stems = stemsOf(items)">
                            <Icon name="ARROW_BACK" />{{ t('nj.massRename.restore') }}
                        </button>
                    </div>
                    <p id="mr-mask-hint" class="muted small">{{ t('nj.massRename.togetherHint') }}</p>
                </div>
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
                    <label class="option" for="mr-remove">
                        {{ t('nj.massRename.removeChars') }}
                        <input
                            id="mr-remove"
                            v-model="options.removeChars"
                            class="field remove"
                            type="text"
                            dir="ltr"
                            autocomplete="off"
                            placeholder="()[]"
                        />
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
                <div class="dialog-buttons" :class="{ 'first-action': first }">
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

.mask-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
}

.mask {
    min-width: 220px;
    font-family: monospace;
}

.remove {
    width: 90px;
}

.small {
    margin: 0;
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

.dialog-buttons {
    align-items: center;
}

.dialog-buttons.first-action {
    flex-direction: row-reverse;
}
</style>
