<script setup lang="ts">
defineProps<{ id: string; title: string }>();
</script>

<template>
  <header class="pi-head">
    <h2 :id="id" class="pi-title">{{ title }}</h2>
    <p v-if="$slots.default" class="pi-lede"><slot /></p>
  </header>
</template>
