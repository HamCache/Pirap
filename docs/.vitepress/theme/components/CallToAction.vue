<script setup lang="ts">
import { withBase } from "vitepress";

const sides = ["left", "right"] as const;
</script>

<template>
  <section class="pi-cta" aria-labelledby="cta-title">
    <svg v-for="side in sides" :key="side" :class="`pi-cta-wave pi-cta-wave--${side}`" viewBox="0 0 180 180" aria-hidden="true">
      <path d="M60 50a56 56 0 0 1 0 80M86 28a90 90 0 0 1 0 124M112 8a122 122 0 0 1 0 164" />
    </svg>
    <h2 id="cta-title" class="pi-cta-title">Try the first version.</h2>
    <p class="pi-cta-text">It opens a workspace, keeps environments and secrets, and follows your git branch. The status page says what comes next.</p>
    <div class="pi-cta-actions">
      <a class="pi-button pi-button--brand" :href="withBase('/guide/install')">Install Pirap</a>
      <a class="pi-button" :href="withBase('/guide/status')">See the status</a>
    </div>
  </section>
</template>
