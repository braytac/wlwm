// Captura las recreaciones web de Windows y vuelca su geometría y colores.
//
//   node recreations.js <Win10online> <win11React/build> <salida>
//
// Son proyectos de terceros que imitan Windows, no Windows: sus valores no
// reemplazan a los medidos en capturas reales. Ver docs/visual-reference.md.
const { chromium } = require("playwright");
const fs = require("fs");
const http = require("http");
const path = require("path");

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".json": "application/json" };

function serve(root) {
  root = path.resolve(root);
  const server = http.createServer((req, res) => {
    let file = path.join(root, decodeURIComponent(new URL(req.url, "http://x").pathname));
    if (file !== root && !file.startsWith(root + path.sep)) return res.writeHead(403).end();
    if (file === root) file = path.join(root, "index.html");
    fs.readFile(file, (err, data) => {
      if (err) return res.writeHead(404).end();
      res.writeHead(200, { "content-type": TYPES[path.extname(file)] || "application/octet-stream" }).end(data);
    });
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok(server)));
}

// Página de 1920x1080 sin acceso a la red externa y sin animaciones en espera.
async function open(browser, server, file, init, arg) {
  const base = `http://127.0.0.1:${server.address().port}`;
  const page = await browser.newPage({ viewport: { width: 1920, height: 1080 }, serviceWorkers: "block" });
  page.setDefaultTimeout(8000);
  await page.route((url) => url.origin !== base, (r) => r.abort());
  if (init) await page.addInitScript(init, arg);
  await page.goto(`${base}/${file}`);
  return page;
}

function recorder(page, dir, values, prefix) {
  fs.mkdirSync(dir, { recursive: true });
  return {
    shot: (name) => page.screenshot({ path: path.join(dir, `${name}.png`) }),
    read: async (name, selector) => {
      const v = await page.evaluate((s) => {
        const e = [...document.querySelectorAll(s)].find((x) => x.getBoundingClientRect().width);
        if (!e) return null;
        const r = e.getBoundingClientRect(), c = getComputedStyle(e);
        return { x: r.x, y: r.y, w: r.width, h: r.height, bg: c.backgroundColor, radius: c.borderRadius };
      }, selector);
      if (!v) throw new Error(`${prefix}.${name}: no existe ${selector}`);
      values[`${prefix}.${name}`] = v;
    },
  };
}

const settle = (page) => page.waitForTimeout(900);

async function win10(browser, server, out, values) {
  const page = await open(browser, server, "windows/pages/desk.html");
  await page.addStyleTag({ content: "body{background:#4a7a9c!important}" });
  const { shot, read } = recorder(page, path.join(out, "win10-recreacion/dark"), values, "win10.dark");
  await settle(page);
  await page.hover(".bar .left .win");
  await settle(page);
  await shot("taskbar-hover");
  await read("taskbar", ".bar");
  await read("taskbar.button.hover", ".bar .left .win");
  await read("taskbar.button.active", ".bar .left .active");
  for (const [name, button, frame] of [
    ["start", ".bar .left .win", ".win-frame"],
    ["volume", ".bar .right .sound", ".sound-frame"],
    ["network", ".bar .right .wifi", ".wifi-frame"],
    ["hidden-icons", ".bar .right .other-run", ".other-run-frame"],
    ["battery", ".bar .right .battery", ".battery-frame"],
    ["calendar", ".bar .right .time", ".time-frame"],
    ["action-center", ".bar .right .message", ".message-frame"],
  ]) {
    await page.click(button);
    await settle(page);
    await shot(name);
    await read(name, frame);
    if (name === "start") {
      await read("start.row", ".win-frame .applist li");
      await page.click(".win-frame .power-item");
      await settle(page);
      await page.hover(".power-menu li");
      await settle(page);
      await shot("power-menu");
      await read("menu.dark", ".power-menu");
      await read("menu.dark.row.hover", ".power-menu li:hover");
    }
    if (name === "action-center") await read("action-center.tile", ".message-frame .win-check");
    await page.click(button);
    await settle(page);
  }
  await page.mouse.click(400, 700, { button: "right" });
  await settle(page);
  await shot("context");
  await read("context", ".contextmenu[name=desktop]");
  await page.hover(".contextmenu[name=desktop] li:nth-child(3)");
  await settle(page);
  await read("context.row.hover", ".contextmenu[name=desktop] li:hover");
  await page.mouse.click(400, 300);
  await read("window.titlebar", ".window-title-bar");
  for (const [name, sel] of [["min", ".window-min-size"], ["close", ".window-close"]]) {
    await page.hover(sel);
    await settle(page);
    await shot(`caption-${name}`);
    await read(`window.${name}.hover`, sel);
  }
  await page.close();
}

async function win11(browser, server, out, values, theme) {
  const page = await open(browser, server, "index.html", (t) => {
    localStorage.setItem("setting", JSON.stringify({
      system: { power: { saver: { state: false }, battery: 100 }, display: { brightness: 100, nightlight: { state: false }, connect: false } },
      person: { name: "Usuario", theme: t, color: "blue" }, devices: { bluetooth: false },
      network: { wifi: { state: true }, airplane: false }, privacy: { location: { state: false } },
    }));
    localStorage.setItem("locked", "false");
  }, theme);
  await page.waitForSelector(".bootscreen", { state: "detached", timeout: 15000 });
  if (await page.$(".lockscreen")) {
    await page.click(".lockscreen");
    await page.click(".lockscreen .signInBtn, .lockscreen .handcr", { timeout: 5000 }).catch(() => {});
    await page.waitForSelector(".lockscreen", { state: "detached", timeout: 10000 });
  }
  await page.addStyleTag({ content: ".background{background:#4a7a9c!important}" });
  const { shot, read } = recorder(page, path.join(out, `win11-recreacion/${theme}`), values, `win11.${theme}`);
  const taskbar = (n) => `.tsbar .tsIcon >> nth=${n}`;
  await page.mouse.click(1500, 300);
  await settle(page);
  await page.hover(taskbar(0));
  await settle(page);
  await shot("taskbar-hover");
  await read("taskbar", ".taskbar");
  await read("taskbar.button.hover", ".tsbar .tsIcon:hover");
  await page.click(taskbar(0));
  await settle(page);
  await shot("start");
  await read("start", ".startMenu");
  await read("start.footer", ".startMenu .menuBar");
  await read("start.app", ".startMenu .pnApp");
  await page.click(".pinnedApps .gpbtn");
  await settle(page);
  await shot("all-apps");
  await read("all-apps.row", ".startMenu .allApp");
  await page.click(taskbar(0));
  await settle(page);
  await page.click(taskbar(1));
  await settle(page);
  await shot("search");
  await read("search", ".startMenu");
  await read("search.box", ".startMenu .searchBar");
  await page.mouse.click(1500, 300);
  await settle(page);
  for (const [name, action, frame] of [
    ["hidden-icons", "BANDTOGG", ".bandpane"],
    ["quick-settings", "PANETOGG", ".sidePane"],
    ["calendar", "CALNTOGG", ".calnpane"],
  ]) {
    await page.click(`[data-action=${action}]`);
    await settle(page);
    await shot(name);
    await read(name, frame);
    if (name === "quick-settings") await read("quick-settings.button", ".sidePane .qkbtn[data-state=false]");
    await page.mouse.click(1000, 300);
    await settle(page);
  }
  await page.mouse.click(1000, 300, { button: "right" });
  await settle(page);
  await shot("context");
  await read("context", ".actmenu");
  await page.hover(".actmenu .menuopt[data-action=refresh]");
  await settle(page);
  await read("context.row.hover", ".actmenu .menuopt:hover");
  await page.mouse.click(1500, 300);
  await page.click(".tsbar [value=explorer] .tsIcon, .tsbar .tsIcon >> nth=4");
  await settle(page);
  const window = ".floatTab[data-hide=false]";
  await read("window", window);
  await read("window.titlebar", `${window} .toolbar`);
  for (const [name, n] of [["min", 0], ["max", 1], ["close", 2]]) {
    await page.hover(`${window} .actbtns .uicon >> nth=${n}`);
    await settle(page);
    if (name === "max") await settle(page); // la vista de acople tarda 1 s en aparecer
    await shot(`caption-${name}`);
    await read(`window.${name}.hover`, `${window} .actbtns .uicon:hover`);
    if (name === "max") await read("window.snap", `${window} .snapcont`);
  }
  await page.close();
}

(async () => {
  const [w10, w11, out] = process.argv.slice(2);
  if (!out) throw new Error("uso: recreations.js <Win10online> <win11React/build> <salida>");
  const servers = await Promise.all([serve(w10), serve(w11)]);
  const browser = await chromium.launch();
  const values = {};
  try {
    const results = await Promise.allSettled([
      win10(browser, servers[0], out, values),
      win11(browser, servers[1], out, values, "light"),
      win11(browser, servers[1], out, values, "dark"),
    ]);
    const failed = results.filter((r) => r.status === "rejected");
    failed.forEach((r) => console.error(r.reason));
    if (failed.length) process.exitCode = 1;
    fs.writeFileSync(path.join(out, "recreaciones.json"), JSON.stringify(values, Object.keys(values).sort().concat(["x", "y", "w", "h", "bg", "radius"]), 1) + "\n");
  } finally {
    await browser.close();
    servers.forEach((s) => s.close());
  }
})();
