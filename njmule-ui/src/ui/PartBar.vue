<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue';
import type { Schemas } from '../api/client';
import { t } from '../i18n';
import { missingSpans } from '../transfers';

// The bar of a download: what we have, what is missing (bluer the more sources have it, red and half as high when none
// has), the blocks being requested, and a thin strip on top for the completed share. Drawn in pixels with sharp edges,
// so that a small gap still shows in its own colour; the start of the file stays on the left in every language.

/** {@code text} tells the share and the parts for those who do not see the bar. */
const props = defineProps<{ parts: Schemas['PartMap']; completed: number; text?: string }>();

const HEIGHT = 22;
const STRIP = 3;
// The parts start a pixel below the strip, whose green no longer touches their colours.
const TOP = STRIP + 1;
const MIDDLE = (TOP + HEIGHT) / 2;

const svg = ref<SVGSVGElement | null>(null);
const width = ref(0);
let observer: ResizeObserver | null = null;

onMounted(() => {
    observer = new ResizeObserver(() => (width.value = svg.value?.clientWidth ?? 0));
    if (svg.value) {
        observer.observe(svg.value);
    }
});

onUnmounted(() => observer?.disconnect());

const scale = computed(() => (props.parts.size > 0 ? width.value / props.parts.size : 0));
const missing = computed(() => missingSpans(props.parts, width.value));
const requested = computed(() =>
    props.parts.requested.map(([start = 0, end = 0]) => ({
        x: start * scale.value,
        width: Math.max(2, (end - start) * scale.value),
    })),
);
const share = computed(() => (props.parts.size > 0 ? Math.min(1, props.completed / props.parts.size) : 0));
</script>

<template>
    <div class="part-bar">
        <svg
            ref="svg"
            class="bar"
            :viewBox="`0 0 ${Math.max(1, width)} ${HEIGHT}`"
            preserveAspectRatio="none"
            shape-rendering="crispEdges"
            role="progressbar"
            :aria-label="t('IDS_DL_PROGRESS')"
            aria-valuemin="0"
            aria-valuemax="100"
            :aria-valuenow="Math.round(share * 100)"
            :aria-valuetext="text"
        >
            <rect class="track" x="0" y="0" :width="width" :height="HEIGHT" />
            <template v-if="parts.size > 0">
                <rect class="have" x="0" :y="TOP" :width="width" :height="HEIGHT - TOP" />
                <template v-for="(r, i) in missing" :key="`m${i}`">
                    <template v-if="r.tone === null">
                        <rect class="track" :x="r.x" :y="TOP" :width="r.width" :height="MIDDLE - TOP" />
                        <rect class="none" :x="r.x" :y="MIDDLE" :width="r.width" :height="HEIGHT - MIDDLE" />
                    </template>
                    <rect
                        v-else
                        class="available"
                        :x="r.x"
                        :y="TOP"
                        :width="r.width"
                        :height="HEIGHT - TOP"
                        :style="{
                            fill: `color-mix(in srgb, var(--nj-part-sources-max) ${r.tone}%, var(--nj-part-sources-min))`,
                        }"
                    />
                </template>
                <rect
                    v-for="(r, i) in requested"
                    :key="`r${i}`"
                    class="requested"
                    :x="r.x"
                    :y="TOP"
                    :width="r.width"
                    :height="HEIGHT - TOP"
                />
                <rect class="done" x="0" y="0" :width="share * width" :height="STRIP" />
            </template>
        </svg>
        <ul class="legend">
            <li><span class="swatch have" />{{ t('nj.legend.have') }}</li>
            <li><span class="swatch requested" />{{ t('nj.legend.requested') }}</li>
            <li><span class="swatch available" />{{ t('nj.legend.sources') }}</li>
            <li><span class="swatch none" />{{ t('nj.legend.noSource') }}</li>
            <li><span class="swatch done" />{{ t('nj.legend.done') }}</li>
        </ul>
    </div>
</template>

<style scoped>
.part-bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

/* 22 px of parts inside the edge, which keeps 3:1 on the pane where a light or a dark part would not. */
.bar {
    display: block;
    width: 100%;
    height: 24px;
    border: 1px solid var(--nj-part-edge);
    border-radius: 2px;
    direction: ltr;
}

.track {
    fill: var(--nj-part-track);
}

.have {
    fill: var(--nj-part-have);
    background: var(--nj-part-have);
}

.available {
    background: linear-gradient(to right, var(--nj-part-sources-min), var(--nj-part-sources-max));
}

.none {
    fill: var(--nj-part-no-source);
    background: linear-gradient(var(--nj-part-track) 50%, var(--nj-part-no-source) 50%);
}

.requested {
    fill: var(--nj-part-requested);
    background: var(--nj-part-requested);
}

.done {
    fill: var(--nj-part-done);
    background: linear-gradient(var(--nj-part-done) 40%, var(--nj-part-track) 40%);
}

/* What each colour means, flowing over as many lines as the pane needs: the words are there, not only the colours. */
.legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--color-fg-muted);
    font-size: 0.85em;
}

.legend li {
    display: inline-flex;
    align-items: center;
    gap: 6px;
}

/* A swatch is drawn as its parts are in the bar, also under the system's high contrast, which would empty it. */
.swatch {
    width: 12px;
    height: 12px;
    border: 1px solid var(--nj-part-edge);
    border-radius: 2px;
    forced-color-adjust: none;
}

.swatch.available {
    width: 24px;
}
</style>
