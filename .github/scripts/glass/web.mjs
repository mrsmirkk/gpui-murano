import { writeFileSync } from "node:fs";
import { chromium } from "playwright";

const out = process.argv[2];
let failed = false;
for (const backend of ["webgpu", "webgl2"]) {
    const browser = await chromium.launch({
        args: [
            "--enable-unsafe-swiftshader",
            "--use-angle=swiftshader",
            "--use-vulkan=swiftshader",
            "--enable-unsafe-webgpu",
            "--use-webgpu-adapter=swiftshader",
            "--enable-features=Vulkan",
            // Headless Chromium has no surface to show WebGPU on, so it copies instead.
            "--disable-vulkan-surface",
        ],
    });
    const page = await browser.newPage({ viewport: { width: 900, height: 640 } });
    const log = [];
    const errors = [];
    page.on("console", (message) => {
        const text = message.text();
        // GPUI logs this when the page closes.
        const closing = text.includes("reason=Destroyed");
        if (message.type() === "error" && !closing) errors.push(text);
        if (!text.startsWith("[DEBUG]")) log.push(`${message.type()}: ${text}`);
    });
    page.on("pageerror", (error) => errors.push(String(error)));
    if (backend === "webgl2") {
        await page.addInitScript(() => {
            Object.defineProperty(Navigator.prototype, "gpu", { value: undefined });
        });
    }
    await page.goto("http://127.0.0.1:8080/glass", { waitUntil: "load" });
    await page.addStyleTag({
        content: "body { background: repeating-linear-gradient(45deg, #fff 0 12px, #ffb347 12px 24px) !important }",
    });
    await page.waitForSelector("canvas", { timeout: 60_000 });
    await page.waitForTimeout(8_000);
    const canvas = await page.locator("canvas").first().boundingBox();
    const middle = canvas.x + canvas.width / 2;
    const row = canvas.y + canvas.height - 38;
    await page.screenshot({ path: `${out}/${backend}-opaque.png` });
    await page.mouse.click(middle, row);
    await page.waitForTimeout(2_000);
    await page.screenshot({ path: `${out}/${backend}-transparent.png` });
    await page.mouse.click(middle + 150, row);
    await page.waitForTimeout(2_000);
    await page.screenshot({ path: `${out}/${backend}-blurred.png` });
    const filter = await page.locator("canvas").first().evaluate((element) => getComputedStyle(element).backdropFilter);
    writeFileSync(`${out}/${backend}.log`, `${log.join("\n")}\nerrors:\n${errors.join("\n")}\n`);
    console.log(backend, { filter, errors });
    if (errors.length > 0 || !filter.startsWith("blur(")) failed = true;
    await browser.close();
}
process.exit(failed ? 1 : 0);
