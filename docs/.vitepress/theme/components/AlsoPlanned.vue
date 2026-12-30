<script setup lang="ts">
import { withBase } from "vitepress";

const items = [
  {
    title: "Flows",
    text: "Connect requests on a canvas and pass a login token from one step to the next.",
    link: "/guide/flows",
    icon: "M6 6m-2.5 0a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0M18 18m-2.5 0a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0M8.5 6H14a4 4 0 0 1 4 4v5.5",
  },
  {
    title: "NFTs",
    text: "Non-functional tests check a flow for speed, errors, response size and basic security.",
    link: "/guide/nfts",
    icon: "M12 3l7 3v5c0 5-3 8-7 10-4-2-7-5-7-10V6zM9 12l2 2 4-4",
  },
  {
    title: "MCP",
    text: "Let an AI program send requests in the workspaces you allow. It never sees a secret.",
    link: "/guide/mcp",
    icon: "M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4",
  },
  {
    title: "History",
    text: "Who changed what, when and on which branch, kept like an audit log.",
    link: "/guide/history",
    icon: "M4 12a8 8 0 1 0 2.5-5.8M4 4v4h4M12 8v4l3 2",
  },
];
</script>

<template>
  <ul class="pi-box">
    <li v-for="item in items" :key="item.title" class="pi-box-item">
      <svg class="pi-box-icon" viewBox="0 0 24 24" width="24" height="24" aria-hidden="true">
        <path :d="item.icon" />
      </svg>
      <h3 class="pi-box-title">
        <a :href="withBase(item.link)">{{ item.title }}</a>
      </h3>
      <p class="pi-box-text">{{ item.text }}</p>
    </li>
  </ul>
</template>
