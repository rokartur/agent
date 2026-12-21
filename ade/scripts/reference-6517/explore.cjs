'use strict';
// Jednorazowe oglądanie okna: node explore.cjs 'kod async z (ctx, L)' — tylko do diagnostyki.
const L = require('./lib.cjs');
(async () => {
  const ctx = await L.connect();
  try {
    await new Function('ctx', 'L', 'p', `return (async()=>{${process.argv[2]}})()`)(ctx, L, ctx.page);
  } finally {
    await ctx.browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
