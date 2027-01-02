<script setup lang="ts">
import { computed } from "vue";
import { useData } from "vitepress";
import { isTerm, type Term } from "../terms";

const { frontmatter } = useData();
const items = computed<Term[]>(() => {
  const terms: unknown = frontmatter.value.terms;
  return Array.isArray(terms) ? terms.filter(isTerm) : [];
});
</script>

<template>
  <dl class="pi-terms">
    <div v-for="item in items" :id="item.name.toLowerCase().replaceAll(' ', '-')" :key="item.name">
      <dt>{{ item.name }}</dt>
      <dd>{{ item.text }}</dd>
    </div>
  </dl>
</template>
