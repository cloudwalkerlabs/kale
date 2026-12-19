import { copyFile, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join, posix, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import GithubSlugger from "github-slugger";
import MarkdownIt from "markdown-it";
import { home, page, screenshots } from "./pages.mjs";

const site = fileURLToPath(new URL(".", import.meta.url));
const repo = fileURLToPath(new URL("..", import.meta.url));
const dist = join(site, "dist");
const manualRoot = "docs/manual";
const github = `https://github.com/${process.env.GITHUB_REPOSITORY ?? "cloudwalkerlabs/reactive"}`;
const markdown = new MarkdownIt();
const files = await readdir(join(repo, manualRoot), { recursive: true, withFileTypes: true });
const chapters = new Map();
const outbound = [];

const manualUrl = (file) => file.endsWith("/README.md")
  ? file.slice("docs/".length, -"README.md".length) + "index.html"
  : file.slice("docs/".length, -".md".length) + ".html";

for (const entry of files.filter((entry) => entry.isFile() && entry.name.endsWith(".md"))) {
  const file = relative(repo, join(entry.parentPath, entry.name)).split(sep).join("/");
  const source = await readFile(join(repo, file), "utf8");
  const tokens = markdown.parse(source, {});
  const slugger = new GithubSlugger();
  const headings = [];
  for (let index = 0; index < tokens.length; index++) {
    const token = tokens[index];
    if (token.type !== "heading_open") continue;
    const title = tokens[index + 1].children
      .filter((child) => ["text", "code_inline", "image"].includes(child.type))
      .map((child) => child.content)
      .join("");
    const id = slugger.slug(title);
    token.attrSet("id", id);
    headings.push({ id, title, level: token.tag });
  }
  chapters.set(file, { tokens, headings, url: manualUrl(file) });
}

function rewriteLinks(tokens, file, chapter) {
  for (const token of tokens) {
    if (token.children) rewriteLinks(token.children, file, chapter);
    if (token.type !== "link_open" && token.type !== "image") continue;
    const attr = token.type === "image" ? "src" : "href";
    const link = token.attrGet(attr);
    if (/^(?:[a-z][a-z0-9+.-]*:|\/)/i.test(link)) continue;

    const [, path, fragment = ""] = /^([^#]*)(#.*)?$/.exec(link);
    const target = path ? posix.normalize(posix.join(posix.dirname(file), decodeURIComponent(path))) : file;
    if (target.startsWith("../")) throw new Error(`${file}: link points outside the repository: ${link}`);
    const destination = chapters.get(target);
    if (destination) {
      outbound.push({ file, link, fragment, destination });
      token.attrSet(attr, (path ? posix.relative(posix.dirname(chapter.url), destination.url) : "") + fragment);
    } else {
      const route = attr === "src" ? "raw" : "blob";
      token.attrSet(attr, `${github}/${route}/master/${target}${fragment}`);
    }
  }
}

async function emit(file, contents) {
  const output = join(dist, file);
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, contents);
}

for (const [file, chapter] of chapters) rewriteLinks(chapter.tokens, file, chapter);
for (const { file, link, fragment, destination } of outbound) {
  if (fragment && !destination.headings.some(({ id }) => id === decodeURIComponent(fragment.slice(1)))) {
    throw new Error(`${file}: manual link has no matching heading: ${link}`);
  }
}

await rm(dist, { recursive: true, force: true });
await emit("index.html", page({ content: home(github), github }));

for (const [file, { tokens, headings, url }] of chapters) {
  const root = posix.relative(posix.dirname(url), ".") + "/";
  const toc = headings.filter(({ level }) => level === "h2" || level === "h3");
  const outline = toc.length > 1 ? `
    <nav class="outline" aria-label="On this page">
      <strong>On this page</strong>
      <ul>${toc.map(({ id, title, level }) => `<li class="${level}"><a href="#${encodeURIComponent(id)}">${markdown.utils.escapeHtml(title)}</a></li>`).join("")}</ul>
    </nav>` : "";
  const content = `<div class="doc-layout">
    <div class="manual">
      <a class="back-link" href="${root}manual/index.html">Manual index</a>
      ${markdown.renderer.render(tokens, markdown.options, {})}
      <a href="${github}/blob/master/${file}">View this page on GitHub</a>
    </div>
    ${outline}
  </div>`;
  await emit(url, page({ title: headings[0]?.title, root, content, github, manual: true }));
}

await mkdir(join(dist, "assets"), { recursive: true });
const assets = [
  [join(site, "style.css"), "style.css"],
  [join(site, "node_modules/@picocss/pico/css/pico.min.css"), "pico.min.css"],
  ...["favicon.svg", "lockup-horizontal.svg"].map((file) => [join(repo, "branding", file), file]),
  ...screenshots.map(({ file }) => [join(site, "screenshots", `${file}.webp`), `${file}.webp`]),
];
await Promise.all(assets.map(([source, name]) => copyFile(source, join(dist, "assets", name))));
console.log(`Built home page and ${chapters.size} manual pages in website/dist`);
