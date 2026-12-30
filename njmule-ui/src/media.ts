// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { Schemas } from './api/client';
import { duration } from './format';

/** Formats extracted MediaInfo fields into `[label, value]` pairs for details panes and dialogs. */
export function mediaRows(m: Schemas['MediaInfo'] | null, t: (key: string) => string): [string, string][] {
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
        const video = [m.videoCodec, m.width && m.height ? `${m.width}×${m.height}` : null].filter(Boolean);
        out.push([t('nj.media.video'), video.join(' · ')]);
    }
    if (m.audioCodec || m.channels || m.sampleRate) {
        const audio = [
            m.audioCodec,
            m.channels ? `${m.channels} ch` : null,
            m.sampleRate ? `${m.sampleRate} Hz` : null,
        ].filter(Boolean);
        out.push([t('nj.media.audio'), audio.join(' · ')]);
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
}
