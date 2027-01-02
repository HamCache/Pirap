<script setup lang="ts">
import { inject } from "vue";
import { useData } from "vitepress";

const { isDark } = useData();
const toggle = inject("toggle-appearance", () => {
  isDark.value = !isDark.value;
});
</script>

<template>
  <button type="button" class="pi-theme" aria-label="Dark theme" title="Switch theme" :aria-pressed="isDark" @click="toggle">
    <svg class="pi-sun" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
      <circle cx="12" cy="12" r="4" />
      <path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.600 5.600l1.400 1.400M17 17l1.400 1.400M18.400 5.600L17 7M7 17l-1.400 1.400" />
    </svg>
    <svg class="pi-moon" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
      <path d="M20 14.500A8.500 8.500 0 0 1 9.500 4a8.500 8.500 0 1 0 10.500 10.500z" />
    </svg>
  </button>
</template>
