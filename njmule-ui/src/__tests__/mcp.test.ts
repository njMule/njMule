// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { afterEach, describe, expect, it, vi } from 'vitest';
import { connect } from '../api/client';
import { mcpEntry } from '../mcp';
import type { Platform } from '../platform';

const COMMAND = { command: 'C:\\njMule\\njmule.exe', args: ['--mcp-bridge'] };

let platform: Platform;
let entry: { mcpServers: { njmule: Record<string, unknown> } };

function givenAWindow(desktop: boolean, elsewhere: boolean, url: string): void {
    platform = { desktop, elsewhere: () => elsewhere } as Platform;
    vi.stubGlobal('window', { location: { href: 'http://nas:4711/' } });
    vi.stubGlobal(
        'fetch',
        vi.fn(async () => Response.json(COMMAND)),
    );
    connect({ url, token: 'secret' }, () => {});
}

async function whenTheEntryIsCopied(): Promise<void> {
    entry = JSON.parse(await mcpEntry(platform));
}

function thenTheAssistantStartsTheProgram(): void {
    expect(entry).toEqual({ mcpServers: { njmule: COMMAND } });
}

function thenTheAssistantCalls(url: string): void {
    expect(entry.mcpServers.njmule).toEqual({
        type: 'http',
        url,
        headers: { Authorization: 'Bearer YOUR_API_TOKEN' },
    });
}

afterEach(() => vi.unstubAllGlobals());

describe('the entry of an assistant', () => {
    it('should start the program when the desktop app shows its own njMule', async () => {
        givenAWindow(true, false, 'http://127.0.0.1:50123/api/v1');
        await whenTheEntryIsCopied();
        thenTheAssistantStartsTheProgram();
    });

    it("should call the web interface when the desktop app shows another computer's njMule", async () => {
        givenAWindow(true, true, 'http://nas:4711/api/v1');
        await whenTheEntryIsCopied();
        thenTheAssistantCalls('http://nas:4711/mcp');
    });

    it('should call the address of the page in a browser', async () => {
        givenAWindow(false, false, 'api/v1');
        await whenTheEntryIsCopied();
        thenTheAssistantCalls('http://nas:4711/mcp');
    });
});
