<script setup lang="ts">
import { withBase } from "vitepress";
import { sectionNote } from "../release";

defineProps<{ phase: number }>();
</script>

<template>
  <p class="pi-note">
    <span><strong>Not released yet.</strong> {{ sectionNote(phase) }} <a :href="withBase('/guide/status')">See the status</a></span>
  </p>
</template>
