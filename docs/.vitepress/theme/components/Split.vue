<script setup lang="ts">
defineProps<{ left: string; right: string }>();
</script>

<template>
  <div class="pi-split">
    <figure class="pi-pane">
      <figcaption class="pi-pane-label">{{ left }}</figcaption>
      <slot name="left" />
    </figure>
    <div class="pi-arrow" aria-hidden="true">
      <svg viewBox="0 0 24 24" width="28" height="28">
        <path d="M5 12h14M13 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </div>
    <figure class="pi-pane pi-pane--out">
      <figcaption class="pi-pane-label">{{ right }}</figcaption>
      <slot name="right" />
    </figure>
  </div>
</template>
