# Kale UI website

Run these commands from the repository root with Node.js 22 or later.

```sh
npm --prefix website ci
npm --prefix website run build
python3 -m http.server 8000 --directory website/dist
```

Open <http://localhost:8000/>. The generated site also works under a URL
prefix such as the GitHub Pages project path.

Edit the landing page and FAQ in `pages.mjs`. Edit the manual in
[`docs/manual`](../docs/manual/README.md). The build turns those Markdown files
into HTML, preserves heading anchors, and points links to other repository
files back to GitHub. The build also copies the brand assets from
[`branding`](../branding/README.md).

The gallery shows the Settings tab of [`widgets-demo`](../examples/widgets-demo).
Run the demo and select **Settings** to refresh a screenshot. Desktop builds
also accept `KALE_DEMO_TAB=settings` to open that tab on launch.

The [Website workflow](../.github/workflows/publish-website.yml) builds matching
pull requests and deploys matching pushes to `master` through GitHub Pages.
The repository's Pages source is **GitHub Actions**. A manual run on `master`
can also deploy the site.
