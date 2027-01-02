<script setup lang="ts">
import { withBase } from "vitepress";

withDefaults(defineProps<{ name: string; alt: string; caption: string; height?: number }>(), { height: 800 });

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
      :height="height"
      loading="lazy"
    />
    <figcaption>{{ caption }}</figcaption>
  </figure>
</template>
