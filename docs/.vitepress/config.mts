import { execFileSync } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { defineConfig, type HeadConfig, type PageData } from "vitepress";
import { isFaqItem, type FaqItem } from "./theme/faq";
import { releaseNote, sectionNote } from "./theme/release";
import { isTerm, type Term } from "./theme/terms";

const changelog = await readFile(new URL("../../CHANGELOG.md", import.meta.url), "utf8");
const releaseTags = execFileSync("git", ["tag", "--list", "v*"], { encoding: "utf8" }).split("\n");
const releasedVersion = [...changelog.matchAll(/^## \[(\d+\.\d+\.\d+)\] - /gm)]
  .map((heading) => heading[1])
  .find((version) => releaseTags.includes(`v${version}`));

const repo = "https://github.com/HamCache/Pirap";
const siteUrl = "https://pirap.hamcache.work";
const siteName = "Pirap";
const changelogUrl = `${repo}/blob/main/CHANGELOG.md`;
const downloadUrl = `${repo}/releases/latest`;
const autodocUrl = "https://axum-autodoc.hamcache.work/";
const sponsorUrl = "https://github.com/sponsors/jirapat-su";
const licenses = ["https://spdx.org/licenses/MIT.html", "https://spdx.org/licenses/Apache-2.0.html"];
const shareImage = `${siteUrl}/social-preview.png`;
const inDevelopment = releasedVersion === undefined;
const description =
  "Pirap is a planned API client for macOS, Windows and Linux, in Go with Wails, React and TypeScript. It will send requests, run Postman-style scripts, keep requests, environments, secrets and history as files in a folder you choose, and follow your git branch.";
const availability = inDevelopment
  ? "Pirap is in planning. No phase has started, so it has no download. Every guide page describes the agreed design."
  : `The latest release of Pirap is ${releasedVersion}, from ${downloadUrl}. A page or section about a feature that is not released yet says so at its start.`;
const softwareId = `${siteUrl}/#software`;
const websiteId = `${siteUrl}/#website`;
const publisherId = `${siteUrl}/#publisher`;

const sidebar = [
  {
    text: "Getting started",
    items: [
      { text: "Why Pirap", link: "/guide/why" },
      { text: "Status", link: "/guide/status" },
      { text: "Install", link: "/guide/install" },
      { text: "First steps", link: "/guide/first-steps" },
      { text: "Use with axum-autodoc", link: "/guide/axum-autodoc" },
    ],
  },
  {
    text: "Essentials",
    items: [
      { text: "Workspace files", link: "/guide/workspace" },
      { text: "Git branches and drafts", link: "/guide/git" },
      { text: "Stage and commit", link: "/guide/commit" },
      { text: "Requests", link: "/guide/requests" },
      { text: "When a request fails", link: "/guide/request-problems" },
      { text: "Environments", link: "/guide/environments" },
      { text: "Secrets", link: "/guide/secrets" },
      { text: "Settings", link: "/guide/settings" },
      { text: "Scripts", link: "/guide/scripts" },
      { text: "Search and keyboard", link: "/guide/keyboard" },
    ],
  },
  {
    text: "Formats and realtime",
    items: [
      { text: "Import and export", link: "/guide/import-export" },
      { text: "SSE, WebSocket and webhooks", link: "/guide/realtime" },
    ],
  },
  {
    text: "Testing",
    items: [
      { text: "Mock servers", link: "/guide/mock-servers" },
      { text: "Flows", link: "/guide/flows" },
      { text: "NFTs", link: "/guide/nfts" },
      { text: "Load tests", link: "/guide/load-tests" },
    ],
  },
  {
    text: "AI and records",
    items: [
      { text: "AI in the app", link: "/guide/ai" },
      { text: "MCP", link: "/guide/mcp" },
      { text: "History", link: "/guide/history" },
    ],
  },
  {
    text: "Reference",
    items: [
      { text: "Versions", link: "/guide/versions" },
      { text: "Architecture", link: "/guide/architecture" },
      { text: "Glossary", link: "/guide/glossary" },
      { text: "Sponsor", link: "/guide/sponsor" },
    ],
  },
];

type PageInfo = {
  title: string;
  description: string;
  faq: FaqItem[];
  terms: Term[];
  note: string | undefined;
};

const pages = new Map<string, PageInfo>();

const list = <T,>(value: unknown, isItem: (item: unknown) => item is T): T[] =>
  Array.isArray(value) ? value.filter(isItem) : [];

const text = (value: unknown): string | undefined =>
  typeof value === "string" && value.length > 0 ? value : undefined;

const isHome = (relativePath: string): boolean => relativePath === "index.md";

const pagePath = (relativePath: string): string =>
  relativePath.replace(/(^|\/)index\.md$/, "$1").replace(/\.md$/, "");

const pageUrl = (relativePath: string): string => `${siteUrl}/${pagePath(relativePath)}`;

const pageInfo = (pageData: PageData): PageInfo => ({
  title: text(pageData.frontmatter.title) ?? pageData.title,
  description: text(pageData.frontmatter.description) ?? description,
  faq: list(pageData.frontmatter.faq, isFaqItem),
  terms: list(pageData.frontmatter.terms, isTerm),
  note: releaseNote(pageData.frontmatter.planned),
});

const jsonLdScript = (data: unknown): HeadConfig => [
  "script",
  { type: "application/ld+json" },
  JSON.stringify(data).replaceAll("<", "\\u003c"),
];

const publisherNode = {
  "@type": "Organization",
  "@id": publisherId,
  name: "HamCache",
  url: "https://github.com/HamCache",
};

const websiteNode = {
  "@type": "WebSite",
  "@id": websiteId,
  name: siteName,
  url: `${siteUrl}/`,
  description,
  inLanguage: "en-US",
  publisher: { "@id": publisherId },
};

const softwareNode = {
  "@type": "SoftwareApplication",
  "@id": softwareId,
  name: siteName,
  description,
  url: `${siteUrl}/`,
  image: shareImage,
  applicationCategory: "DeveloperApplication",
  operatingSystem: "macOS, Windows, Linux",
  license: licenses,
  ...(inDevelopment
    ? { creativeWorkStatus: "Planned" }
    : { softwareVersion: releasedVersion, releaseNotes: changelogUrl, downloadUrl }),
  publisher: { "@id": publisherId },
};

const autodocNode = {
  "@type": "SoftwareSourceCode",
  name: "axum-autodoc",
  url: autodocUrl,
  programmingLanguage: "Rust",
};

const faqNode = (url: string, faq: FaqItem[]) => ({
  "@type": "FAQPage",
  "@id": `${url}#faq`,
  isPartOf: { "@id": websiteId },
  mainEntity: faq.map(({ q, a }) => ({
    "@type": "Question",
    name: q,
    acceptedAnswer: { "@type": "Answer", text: a },
  })),
});

const structuredData = (pageData: PageData, info: PageInfo, url: string): unknown => {
  const shared = [publisherNode, websiteNode, softwareNode];
  const questions = info.faq.length > 0 ? [faqNode(url, info.faq)] : [];
  if (isHome(pageData.relativePath)) {
    return { "@context": "https://schema.org", "@graph": [...shared, ...questions] };
  }

  const modified = pageData.lastUpdated ? { dateModified: new Date(pageData.lastUpdated).toISOString() } : {};
  const article = {
    "@type": "TechArticle",
    "@id": `${url}#article`,
    headline: info.title,
    description: info.description,
    url,
    mainEntityOfPage: url,
    image: shareImage,
    inLanguage: "en-US",
    ...modified,
    author: { "@id": publisherId },
    publisher: { "@id": publisherId },
    about: { "@id": softwareId },
    mentions: autodocNode,
    isPartOf: { "@id": websiteId },
  };
  const breadcrumb = {
    "@type": "BreadcrumbList",
    itemListElement: [
      { "@type": "ListItem", position: 1, name: siteName, item: `${siteUrl}/` },
      { "@type": "ListItem", position: 2, name: info.title, item: url },
    ],
  };
  const glossary =
    info.terms.length > 0
      ? [
          {
            "@type": "DefinedTermSet",
            "@id": `${url}#terms`,
            name: info.title,
            hasDefinedTerm: info.terms.map((term) => ({ "@type": "DefinedTerm", name: term.name, description: term.text })),
          },
        ]
      : [];
  return { "@context": "https://schema.org", "@graph": [...shared, article, breadcrumb, ...glossary, ...questions] };
};

const absoluteLinks = (markdown: string, pageUrlValue: string): string =>
  markdown.replace(/(\]\()([^)\s]+)(\))/g, (match, open: string, target: string, close: string) =>
    /^https?:/.test(target) ? match : `${open}${new URL(target, pageUrlValue).href}${close}`,
  );

const attribute = (tag: string, name: string): string =>
  new RegExp(`\\b${name}="([^"]*)"`).exec(tag)?.[1] ?? "";

const withFrontmatterText = (source: string, faq: FaqItem[], terms: Term[]): string =>
  source
    .replace("<Faq />", () => faq.map(({ q, a }) => `### ${q}\n\n${a}`).join("\n\n"))
    .replace("<Terms />", () => terms.map((term) => `**${term.name}**: ${term.text}`).join("\n\n"));

const markdownBody = (source: string, info: PageInfo, pageUrlValue: string): string => {
  const body = absoluteLinks(withFrontmatterText(source, info.faq, info.terms), pageUrlValue)
    .replace(/^---\n[\s\S]*?\n---\n+/, "")
    .replace(
      /<Shot [^>]*\/>/g,
      (tag) =>
        `![${attribute(tag, "alt")}](${siteUrl}/screens/${attribute(tag, "name")}-light.webp)\n\n${attribute(tag, "caption")}`,
    )
    .replace(/<Planned :phase="(\d)" \/>/g, (_, phase: string) => `> Not released yet. ${sectionNote(Number(phase))}`)
    .trim();
  return info.note === undefined ? body : `> Not released yet. ${info.note}\n\n${body}`;
};

export default defineConfig({
  title: siteName,
  description,
  lang: "en-US",
  cleanUrls: true,
  lastUpdated: true,
  head: [
    ["link", { rel: "icon", type: "image/svg+xml", href: "/logo.svg" }],
    ["link", { rel: "apple-touch-icon", href: "/apple-touch-icon.png" }],
    ["meta", { name: "color-scheme", content: "light dark" }],
    ["meta", { name: "theme-color", media: "(prefers-color-scheme: light)", content: "#ffffff" }],
    ["meta", { name: "theme-color", media: "(prefers-color-scheme: dark)", content: "#080c13" }],
    ["meta", { property: "og:site_name", content: siteName }],
    ["meta", { property: "og:locale", content: "en_US" }],
    ["meta", { property: "og:image", content: shareImage }],
    ["meta", { property: "og:image:width", content: "1280" }],
    ["meta", { property: "og:image:height", content: "640" }],
    ["meta", { property: "og:image:alt", content: "Pirap, an API client for macOS, Windows and Linux. No account. No cloud. No tracking." }],
    ["meta", { name: "twitter:card", content: "summary_large_image" }],
    ["meta", { name: "twitter:image", content: shareImage }],
  ],
  sitemap: { hostname: siteUrl },
  titleTemplate: `:title | ${siteName}`,
  transformPageData(pageData) {
    pages.set(pageData.relativePath, pageInfo(pageData));
  },
  transformHead({ pageData, page }) {
    if (page === "404.md") return [["meta", { name: "robots", content: "noindex" }]];

    const info = pageInfo(pageData);
    const url = pageUrl(pageData.relativePath);
    const home = isHome(pageData.relativePath);
    const title = home ? info.title : `${info.title} | ${siteName}`;
    const markdownUrl = home ? `${siteUrl}/llms.txt` : `${url}.md`;

    return [
      ["link", { rel: "canonical", href: url }],
      ["link", { rel: "alternate", type: home ? "text/plain" : "text/markdown", href: markdownUrl }],
      ["meta", { name: "robots", content: "index, follow, max-image-preview:large, max-snippet:-1" }],
      ["meta", { property: "og:type", content: home ? "website" : "article" }],
      ["meta", { property: "og:title", content: title }],
      ["meta", { property: "og:description", content: info.description }],
      ["meta", { property: "og:url", content: url }],
      ["meta", { name: "twitter:title", content: title }],
      ["meta", { name: "twitter:description", content: info.description }],
      jsonLdScript(structuredData(pageData, info, url)),
    ];
  },
  async buildEnd({ srcDir, outDir }) {
    const summary = [
      `# ${siteName}`,
      "",
      `> ${description}`,
      "",
      `${availability} Its sister project axum-autodoc, a published Rust crate, writes the OpenAPI documents that Pirap imports from version 0.3.0.`,
      "",
    ];
    const index = [...summary];
    const full = [...summary];

    for (const group of sidebar) {
      index.push(`## ${group.text}`, "");
      for (const item of group.items) {
        const relativePath = `${item.link.slice(1)}.md`;
        const info = pages.get(relativePath);
        if (info === undefined) throw new Error(`The sidebar links to ${item.link}, which has no page`);

        const url = pageUrl(relativePath);
        const body = markdownBody(await readFile(path.join(srcDir, relativePath), "utf8"), info, url);
        const target = path.join(outDir, relativePath);
        await mkdir(path.dirname(target), { recursive: true });
        await writeFile(target, `${body}\n`);
        index.push(`- [${item.text}](${url}.md): ${info.description}`);
        full.push(`Source: ${url}`, "", body, "");
      }
      index.push("");
    }
    index.push(
      "## Links",
      "",
      `- [Documentation home](${siteUrl}/): the full site`,
      `- [All pages in one file](${siteUrl}/llms-full.txt): every page as Markdown`,
      `- [Source code](${repo}): GitHub repository`,
      `- [Changelog](${changelogUrl}): changes in each version`,
      `- [Sponsor](${sponsorUrl}): support the work through GitHub Sponsors`,
      `- [axum-autodoc](${autodocUrl}): the sister project, OpenAPI documents from plain axum handlers`,
      `- [axum-autodoc page list](${autodocUrl}llms.txt): its llms.txt`,
      "",
    );

    await writeFile(path.join(outDir, "llms.txt"), index.join("\n"));
    await writeFile(path.join(outDir, "llms-full.txt"), full.join("\n"));
  },
  markdown: {
    theme: { light: "github-light-high-contrast", dark: "github-dark-dimmed" },
  },
  themeConfig: {
    logo: "/logo.svg",
    siteTitle: siteName,
    nav: [
      { text: "Guide", link: "/guide/why", activeMatch: "/guide/(?!status|sponsor)" },
      { text: "Status", link: "/guide/status" },
      { text: "axum-autodoc", link: autodocUrl },
      { text: "Sponsor", link: "/guide/sponsor" },
      {
        text: releasedVersion ?? "Unreleased",
        items: [
          { text: "Install", link: "/guide/install" },
          { text: "Changelog", link: changelogUrl },
          { text: "How versions work", link: "/guide/versions" },
        ],
      },
    ],
    sidebar: { "/guide/": sidebar },
    socialLinks: [{ icon: "github", link: repo }],
    editLink: {
      pattern: `${repo}/edit/main/docs/:path`,
      text: "Edit this page on GitHub",
    },
    search: {
      provider: "local",
      options: {
        _render(source, env, md) {
          md.render(source, env);
          const faq = list(env.frontmatter?.faq, isFaqItem);
          const terms = list(env.frontmatter?.terms, isTerm);
          return md.render(withFrontmatterText(source, faq, terms), env);
        },
      },
    },
    outline: { level: [2, 3] },
    footer: {
      message: `${inDevelopment ? "Pirap is in planning, with no release yet." : `Latest release: <a href="${downloadUrl}">${releasedVersion}</a>.`} MIT or Apache-2.0 license. Sister project: <a href="${autodocUrl}">axum-autodoc</a>. <a href="${sponsorUrl}">Sponsor the work</a>.`,
      copyright: "Copyright © 2026 Jirapat Sukhonthapong. Pirap (พิราบ) is Thai for pigeon, the bird that carries messages.",
    },
  },
});
