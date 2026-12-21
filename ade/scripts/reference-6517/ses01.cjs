'use strict';
// SES-01 na prawdziwym T3 6517: wiadomość "Pick two colours and suggest one more.",
// pytanie "Which colours?", nagłówek "Colours", multiSelect, opcje Red (warm), Blue (cold),
// Green (neutral). Stan: wybrane Blue i Red, wpisano "Violet". Macierz: 3 rozmiary x 2 motywy.
const L = require('./lib.cjs');

(async () => {
  const ctx = await L.connect();
  const { page } = ctx;
  try {
    await L.ensureSystemTheme(ctx);
    await page.keyboard.press('Escape');
    await viewportReset(ctx);
    await L.newThread(page);
    await ensureModel(page);
    await L.send(page, 'Pick two colours and suggest one more.');

    const form = page.getByRole('group', { name: 'Which colours?' });
    await form.waitFor({ timeout: 30000 });
    const options = await form.getByRole('button').allInnerTexts();
    // Wszystkie trzy opcje, żadna zaznaczona, kolejność ze schematu.
    L.log('opcje przed wyborem:', JSON.stringify(options));

    const read = () =>
      page.evaluate(() => ({
        pressed: [...document.querySelectorAll('[role=group] button[aria-pressed=true]')].map((b) => b.textContent.replace(/\s+/g, ' ').trim()),
        typed: document.querySelector('[data-testid="composer-editor"]')?.innerText.trim(),
        header: [...document.querySelectorAll('button[aria-expanded]')].map((b) => b.textContent).filter((t) => t === 'Colours'),
        placeholder: document.querySelector('[data-testid="composer-editor"]')?.getAttribute('aria-placeholder'),
        submitDisabled: document.querySelector('button[aria-label="Submit"], button:is([type=submit])')?.disabled ?? null,
      }));
    await form.getByRole('button', { name: /^Blue/ }).click();
    await form.getByRole('button', { name: /^Red/ }).click();
    const beforeTyping = await read();
    L.log('po wyborze Blue i Red:', JSON.stringify(beforeTyping));
    if (beforeTyping.pressed.length !== 2) throw new Error('wybór Blue i Red nie jest zaznaczony');
    await L.composer(page).click();
    await page.keyboard.type('Violet');
    await page.waitForTimeout(400);
    // W T3 6517 własny tekst zastępuje zaznaczenie (packages/client-runtime pendingUserInput.ts):
    // opcje są odznaczone, a odpowiedź to sam tekst. To zachowanie wzorca, nie błąd skryptu.
    const state = { beforeTyping, afterTyping: await read() };
    L.log('po wpisaniu Violet:', JSON.stringify(state.afterTyping));
    if (state.afterTyping.typed !== 'Violet') throw new Error('Violet nie został wpisany');

    const taken = await L.matrix(ctx, 'ses01', { scenario: 'SES-01', state });
    L.log(JSON.stringify(taken));

    // Wyślij i zapisz, co dokładnie dostał agent (jedna odpowiedź).
    await page.getByRole('button', { name: 'Submit', exact: true }).click();
    await page.waitForFunction(() => !document.querySelector('[role=group][aria-label="Which colours?"]'), null, { timeout: 30000 });
    await page.waitForTimeout(2500);
    const answer = L.fs.existsSync(L.BASE + '/logs/agent.jsonl.elicitation')
      ? L.fs.readFileSync(L.BASE + '/logs/agent.jsonl.elicitation', 'utf8').trim().split('\n').slice(-1)[0]
      : null;
    L.log('odpowiedź dla agenta:', answer);
    L.fs.writeFileSync(`${L.SHOTS}/ses01-result.json`, JSON.stringify({ options, state, answer: answer && JSON.parse(answer) }, null, 1));
  } finally {
    await ctx.browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });

async function viewportReset(ctx) {
  await ctx.cdp.send('Emulation.clearDeviceMetricsOverride').catch(() => {});
}

async function ensureModel(page) {
  const choose = page.getByRole('button', { name: 'Choose model' });
  if (await choose.count()) {
    await choose.click();
    await page.getByRole('option', { name: /Synthetic 1/ }).first().click();
    await page.keyboard.press('Escape');
  }
}
