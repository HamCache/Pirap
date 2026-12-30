<script setup lang="ts">
import { withBase } from "vitepress";

defineProps<{ name: string; alt: string; caption: string }>();

const themes = ["light", "dark"] as const;
</script>

<template>
  <figure class="pi-shot">
    <img
      v-for="theme in themes"
      :key="theme"
      :class="`pi-shot-${theme}`"
      :src="withBase(`/screens/${name}-${theme}.webp`)"
      :alt="alt"
      width="1280"
      height="800"
      loading="lazy"
    />
    <figcaption>{{ caption }}</figcaption>
  </figure>
</template>
