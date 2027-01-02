<script setup lang="ts">
import { computed } from "vue";
import { useData, withBase } from "vitepress";
import { releaseNote } from "../release";

const { frontmatter } = useData();
const note = computed(() => releaseNote(frontmatter.value.planned));
</script>

<template>
  <p v-if="note" class="pi-note">
    <span><strong>Not released yet.</strong> {{ note }} <a :href="withBase('/guide/status')">See the status</a></span>
  </p>
</template>
