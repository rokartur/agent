'use strict';
// Pierwsze uruchomienie czystego HOME: dodaje projekt colours-demo i łączy dostawcę Antigravity
// (atrapa agy, klucz-atrapa). Kroki były wykonane ręcznie przez CDP (explore.cjs), ten plik
// składa je w całość; NIE był jeszcze uruchamiany jako skrypt (patrz reference-6517.md).
const L = require('./lib.cjs');

(async () => {
  const ctx = await L.connect();
  const { page } = ctx;
  try {
    await page.getByRole('button', { name: 'Add project' }).last().click();
    await page.getByRole('option', { name: /Local folder/ }).click();
    await page.getByRole('combobox', { name: /Enter path/ }).fill(`${L.BASE}/workspace/colours-demo`);
    await page.waitForTimeout(600);
    await page.getByRole('button', { name: /Add \(Enter\)/ }).click();
    await page.getByRole('button', { name: /^New thread in colours-demo$/ }).first().waitFor({ timeout: 30000 });

    // Ustawienia -> Providers -> Antigravity -> Connect (ładuje modele z atrapy).
    await page.getByRole('button', { name: 'Settings' }).first().click();
    await page.getByRole('button', { name: 'Providers' }).click();
    await page.getByRole('button', { name: 'Select Antigravity' }).click();
    const connect = page.getByRole('button', { name: 'Connect', exact: true });
    if (await connect.count()) await connect.click();
    await page.getByText('Synthetic 1').first().waitFor({ timeout: 30000 });
    await page.getByRole('button', { name: 'Close', exact: true }).first().click();
    L.log('bootstrap ok');
  } finally {
    await ctx.browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
