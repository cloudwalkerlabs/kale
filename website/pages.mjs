import MarkdownIt from "markdown-it";

const escape = MarkdownIt().utils.escapeHtml;

export function page({ title, root = "./", content, github, manual = false }) {
  return `<!doctype html>
<html lang="en" data-theme="light">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="description" content="Speck UI is a Rust framework for building cross-platform apps with native widgets and fine-grained reactivity.">
  <title>${title ? `${escape(title)} · Speck UI` : "Speck UI — Native apps in Rust"}</title>
  <link rel="icon" href="${root}assets/favicon.svg" type="image/svg+xml">
  <link rel="stylesheet" href="${root}assets/pico.min.css">
  <link rel="stylesheet" href="${root}assets/style.css">
</head>
<body>
  <a class="skip-link" href="#main">Skip to content</a>
  <header class="site-header">
    <nav class="container" aria-label="Main navigation">
      <a class="brand" href="${root}index.html"><img src="${root}assets/lockup-horizontal.svg" alt="Speck UI" width="132" height="33"></a>
      <ul>
        <li><a href="${root}manual/index.html"${manual ? ' aria-current="true"' : ""}>Manual</a></li>
        <li><a href="${root}index.html#faq">FAQ</a></li>
        <li><a href="${github}">GitHub</a></li>
      </ul>
    </nav>
  </header>
  <main id="main" class="container">
    ${content}
  </main>
  <footer class="container site-footer">
    <span>Speck UI</span>
    <a href="${github}/blob/master/LICENSE">MIT license</a>
  </footer>
</body>
</html>
`;
}

export const screenshots = [
  { file: "macos", label: "macOS", backend: "AppKit", width: 640, height: 905 },
  { file: "linux", label: "Linux", backend: "GTK 4", width: 460, height: 780 },
  { file: "windows", label: "Windows", backend: "WinUI 3", width: 460, height: 780 },
  { file: "ios", label: "iOS", backend: "UIKit", width: 640, height: 1392 },
  { file: "android", label: "Android", backend: "Android Views", width: 640, height: 1423 },
];

export function home(github) {
  return `<section class="hero" aria-labelledby="hero-title">
    <div>
      <h1 id="hero-title">Build native apps in Rust.</h1>
      <p>Share UI, state, and app logic across five platforms. Speck UI connects fine-grained signals directly to native widgets.</p>
      <div class="actions">
        <a href="./manual/01-welcome/getting-started.html" role="button">Quick start</a>
        <a href="${github}/tree/master/examples">Explore examples <span aria-hidden="true">↗</span></a>
      </div>
    </div>
    <div class="code-panel">
      <p class="code-label">A reactive counter label</p>
      <pre><code><span class="keyword">let</span> count = ctx.create_signal(<span class="literal">0</span>);

<span class="keyword">let</span> count_for_label = count.clone();
ctx.child(<span class="control">Label</span>::new(<span class="keyword">move</span> || {
    format!(<span class="literal">"Count: {}"</span>, count_for_label.read())
}));</code></pre>
      <p class="code-note">When <code>count</code> changes, Speck UI updates the native label.</p>
    </div>
  </section>
  <section class="showcase" aria-labelledby="showcase-title">
    <h2 id="showcase-title">Native widgets in action</h2>
    <p>The same <a href="${github}/tree/master/examples/widgets-demo">Settings screen</a> running on five platforms.</p>
    <div class="gallery">
      ${screenshots.map(({ file, label, backend, width, height }) => `
        <figure>
          <a href="./assets/${file}.webp">
            <img src="./assets/${file}.webp" alt="Widgets Demo Settings screen on ${label}" width="${width}" height="${height}" loading="lazy" decoding="async">
          </a>
          <figcaption><strong>${label}</strong> <span>${backend}</span></figcaption>
        </figure>`).join("")}
    </div>
  </section>
  <section class="learn" aria-labelledby="learn-title">
    <h2 id="learn-title">Read the manual</h2>
    <ul class="manual-links">
      <li><a href="./manual/01-welcome/getting-started.html">Set up your first app</a></li>
      <li><a href="./manual/02-reactivity/signals.html">Learn signals and reactivity</a></li>
      <li><a href="./manual/03-ui/widgets-overview.html">Browse native widgets</a></li>
      <li><a href="./manual/index.html">Open the full manual</a></li>
    </ul>
  </section>
  <section id="faq" aria-labelledby="faq-title">
    <h2 id="faq-title">FAQ</h2>
    <details>
      <summary>Which platforms does Speck UI support?</summary>
      <p>macOS (AppKit), iOS (UIKit), Android (Views), Linux (GTK 4), and Windows (WinUI 3). See the <a href="./manual/06-native/ejecting-and-packaging.html">platform setup guide</a> for toolchain requirements.</p>
    </details>
    <details>
      <summary>What happens when a signal changes?</summary>
      <p>Component setup runs once. When a signal changes, the effects that read it update the affected widget properties. Start with <a href="./manual/02-reactivity/signals.html">signals</a>.</p>
    </details>
    <details>
      <summary>Can I use a platform-specific view?</summary>
      <p>Yes. Wrap a native control with <code>NativeView</code> or mount a Speck UI subtree in an existing native app. See <a href="./manual/06-native/native-views.html">native escape hatches</a>.</p>
    </details>
    <details>
      <summary>How do I test my UI?</summary>
      <p>Use <code>MockPlatform</code> and <code>TestHarness</code> to exercise components and inspect widget state in headless Rust tests. See <a href="./manual/05-app/testing.html">testing components</a>.</p>
    </details>
    <p><a href="./manual/07-reference/pitfalls.html">Common pitfalls and more answers</a></p>
  </section>`;
}
