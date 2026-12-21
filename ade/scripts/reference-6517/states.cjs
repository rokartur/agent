'use strict';
// Stan 2: długi wątek, strumień, odmowa, błąd, otwarte menu, diff i terminal.
// Użycie: states.cjs long|stream|deny|error|menu|diff|terminal   (każdy w nowym wątku)
const L = require('./lib.cjs');
const which = process.argv[2];
const gate = `${L.BASE}/logs/stream.hold`;

const scenarios = {
  // 14 tur z Markdownem, listami i blokiem kodu; zrzuty na końcu wątku.
  async long(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    for (let turn = 1; turn <= 14; turn += 1) {
      await L.send(page, `Describe the palette module, turn ${turn}.`);
      await L.waitIdle(page);
    }
    await scrollEnd(page);
    L.log(JSON.stringify(await L.matrix(ctx, 'long', { scenario: 'long-thread', turns: 14 }, { before: ({page}) => scrollEnd(page) })));
  },

  // Strumień: bramka wstrzymuje agenta, więc stan "Working" trwa przez cały pomiar.
  async stream(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    L.fs.writeFileSync(gate, 'hold');
    try {
      await L.send(page, 'Stream slowly, please.');
      await page.waitForFunction(() => document.body.innerText.includes('Paragraph 8.'), null, { timeout: 60000 });
      // Każdy zrzut musi powstać w trakcie tury (przycisk Stop generation istnieje).
      const midStream = async () => {
        if ((await page.getByRole('button', { name: 'Stop generation' }).count()) === 0) throw new Error('strumień zakończył się przed zrzutem');
      };
      L.log(JSON.stringify(await L.matrix(ctx, 'stream', { scenario: 'streaming' }, { before: midStream })));
    } finally {
      L.fs.rmSync(gate, { force: true });
    }
    await L.waitIdle(page, 180000);
    await L.viewport(ctx, 1100, 780);
    await L.theme(ctx, 'light');
    L.log(JSON.stringify(await L.shot(ctx, 'stream-finished-1100x780-light', { scenario: 'stream-finished' })));
  },

  // Odmowa: tryb Supervised, agent prosi o zgodę na `bun test`, użytkownik odmawia.
  async deny(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    await choosePermissions(page, 'Supervised');
    await L.send(page, 'Run the tests please.');
    await page.getByRole('group', { name: 'Command approval' }).waitFor({ timeout: 60000 });
    L.log(JSON.stringify(await L.matrix(ctx, 'deny-pending', { scenario: 'permission-pending' })));
    await page.getByRole('group', { name: 'Command approval' }).getByRole('button', { name: 'Deny', exact: true }).click();
    await L.waitIdle(page);
    await page.getByText(/permission was denied/).first().waitFor({ timeout: 30000 });
    L.log(JSON.stringify(await L.matrix(ctx, 'deny-result', { scenario: 'permission-denied' })));
  },

  // Błąd dostawcy: agent odpowiada błędem JSON-RPC.
  async error(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    await L.send(page, 'Fail now.');
    await page.getByText('Provider turn failed.').first().waitFor({ timeout: 60000 });
    await L.waitIdle(page);
    L.log(JSON.stringify(await L.matrix(ctx, 'error', { scenario: 'provider-error' })));
  },

  // Otwarte menu: Permissions w kompozytorze i Thread actions w nagłówku.
  async menu(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    // ACP udostępnia wybór uprawnień przed pierwszą wiadomością wątku.
    const open = async () => {
      await page.getByRole('button', { name: /^Permissions:/ }).last().click();
      await page.getByRole('menu').first().waitFor();
      await page.waitForTimeout(300);
    };
    const close = async () => { await page.keyboard.press('Escape'); await page.waitForTimeout(200); };
    L.log(JSON.stringify(await L.matrix(ctx, 'menu-permissions', { scenario: 'menu-permissions' }, { before: open, after: close })));
    await L.send(page, 'Describe the palette module, turn 1.');
    await L.waitIdle(page);
    const actions = async () => {
      await page.getByRole('button', { name: /^Thread actions for/ }).click();
      await page.getByRole('menu').first().waitFor();
      await page.waitForTimeout(300);
    };
    L.log(JSON.stringify(await L.matrix(ctx, 'menu-thread-actions', { scenario: 'menu-thread-actions' }, { before: actions, after: close })));
  },

  // Diff: agent naprawdę zmienia pliki w repozytorium testowym, a T3 liczy diff z gita.
  async diff(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    await L.send(page, 'Edit the file src/palette.ts to add Violet.');
    await L.waitIdle(page);
    await page.getByText(/I added Violet/).first().waitFor({ timeout: 60000 });
    await page.getByRole('button', { name: 'Toggle right panel' }).click();
    await page.getByRole('button', { name: 'Diff D', exact: true }).click();
    await expandDiff(page);
    L.log(JSON.stringify(await L.matrix(ctx, 'diff', { scenario: 'diff' })));
  },

  // Terminal: szuflada z powłoką /bin/sh na prywatnym HOME; wynik prawdziwych poleceń.
  async terminal(ctx) {
    const { page } = ctx;
    await fresh(ctx);
    const input = page.getByRole('textbox', { name: 'Terminal input' });
    if (!await input.isVisible()) await page.getByRole('button', { name: 'Toggle terminal drawer' }).click();
    await input.waitFor({ timeout: 30000 });
    await page.waitForFunction(() => /sh-[0-9.]+\$/.test(document.querySelector('[aria-label="Terminal"]')?.textContent ?? ''), null, {timeout:30000});
    await input.focus();
    await page.keyboard.press('Control+u');
    await page.keyboard.press('Control+l');
    const marker = `${L.BASE}/logs/terminal-done`;
    L.fs.rmSync(marker, { force: true });
    await page.keyboard.type("ls -la && git status --short && echo reference-terminal-done | tee ../../logs/terminal-done", {delay:12});
    await page.keyboard.press('Enter');
    const until = Date.now() + 30000;
    while (!L.fs.statSync(marker, {throwIfNoEntry:false})?.size && Date.now() < until) await page.waitForTimeout(100);
    if (L.fs.readFileSync(marker, 'utf8').trim() !== 'reference-terminal-done') throw new Error('powłoka nie zakończyła polecenia');
    await page.waitForTimeout(800);
    L.log(JSON.stringify(await L.matrix(ctx, 'terminal', { scenario: 'terminal' })));
  },
};

async function expandDiff(page) {
  await page.getByRole('group', {name:'3 additions, 0 deletions'}).waitFor();
  await page.getByRole('button', {name:'Expand all files'}).click();
  await page.getByRole('button', {name:'Collapse src/palette.ts'}).waitFor();
  await page.getByRole('button', {name:'Collapse src/violet.ts'}).waitFor();
  await page.waitForTimeout(500);
}

async function fresh(ctx) {
  await L.ensureSystemTheme(ctx);
  // Zaproszenie "Enjoying T3 Code?" zasłania róg okna; odrzucenie zapisuje się w ustawieniach klienta.
  const dismiss = ctx.page.getByRole('dialog', { name: 'Enjoying T3 Code?' }).getByRole('button', { name: 'Dismiss', exact: true });
  if (await dismiss.count()) await dismiss.click();
  await ctx.cdp.send('Emulation.clearDeviceMetricsOverride').catch(() => {});
  await ctx.page.keyboard.press('Escape');
  await L.newThread(ctx.page);
}

async function choosePermissions(page, name) {
  await page.getByRole('button', { name: /^Permissions:/ }).last().click();
  await page.getByRole('menuitemradio', { name }).click();
  await page.waitForTimeout(300);
}

async function scrollEnd(page) {
  await page.evaluate(() => {
    for (const el of document.querySelectorAll('*')) {
      if (el.scrollHeight > el.clientHeight + 50 && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) el.scrollTop = el.scrollHeight;
    }
  });
  await page.waitForTimeout(400);
}

(async () => {
  if (!scenarios[which]) throw new Error('scenariusze: ' + Object.keys(scenarios).join(', '));
  const ctx = await L.connect();
  try {
    await scenarios[which](ctx);
  } finally {
    await ctx.browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
