// Optional acceptance test. Use an already installed Playwright and Chromium;
// the resource example itself requires neither Node nor JavaScript.
const { chromium } = require(process.env.PLAYWRIGHT_PATH);
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');

(async () => {
  const root = path.resolve('dist');
  const routes = new Map([
    ['/', 'index.html'], ['/deployments/demo-01', 'deployments/demo-01/index.html'],
    ['/style.css', 'style.css'], ['/syntyr.core.css', 'syntyr.core.css'],
    ['/syntyr.semantic.css', 'syntyr.semantic.css'],
  ]);
  const server = http.createServer((req, res) => {
    const name = routes.get(new URL(req.url, 'http://localhost').pathname);
    const file = name && path.join(root, name);
    if (!file || !fs.existsSync(file)) { res.writeHead(404); res.end(); return; }
    res.writeHead(200, {'Content-Type': name.endsWith('.css') ? 'text/css' : 'text/html; charset=utf-8'});
    res.end(fs.readFileSync(file));
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  let browser;
  try {
    browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, headless: true });
    const base = `http://127.0.0.1:${server.address().port}`;
    for (const viewport of [{width:1280,height:800}, {width:375,height:812}]) {
      const context = await browser.newContext({ viewport, javaScriptEnabled: false });
      const page = await context.newPage();
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      page.on('response', response => { if (response.status() >= 400) errors.push(`${response.status()} ${response.url()}`); });
      await page.goto(`${base}/`);
      assert.equal(await page.getByRole('heading', {name:'Deployments', exact:true}).count(), 1);
      assert.equal(await page.getByRole('table', {name:'Example deployments'}).count(), 1);
      await page.keyboard.press('Tab');
      await page.keyboard.press('Tab');
      assert.equal(await page.locator(':focus').textContent(), 'demo-01');
      await page.keyboard.press('Enter');
      await page.waitForURL(`${base}/deployments/demo-01`);
      assert.equal(await page.getByRole('heading', {name:'Deployment details'}).count(), 1);
      assert.equal(await page.locator('dl dt').count(), 4);
      assert.equal(await page.getByRole('list', {name:'Deployment events'}).getByRole('listitem').count(), 2);
      assert.equal(await page.locator('time[datetime="2026-01-01T00:00:01Z"]').count(), 1);
      await page.getByRole('link', {name:'Back to deployments'}).click();
      await page.waitForURL(`${base}/`);
      assert.deepEqual(errors, []);
      await context.close();
      console.log(`PASS ${viewport.width}: JavaScript disabled, semantic roles, keyboard navigation, timeline, return link, HTTP and console`);
    }
  } finally {
    if (browser) await browser.close();
    server.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
