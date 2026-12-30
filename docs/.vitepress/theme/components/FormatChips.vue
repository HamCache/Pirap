<script setup lang="ts">
const formats = [
  { name: "OpenAPI", detail: "3.0, 3.1 and 3.2, in and out. Swagger 2.0, in" },
  { name: "Postman", detail: "v2.1 and environments, in and out. v2.0 and v3, in" },
  { name: "Insomnia", detail: "v5, in and out. v4, in" },
  { name: "Bruno", detail: "With OpenCollection, in and out" },
  { name: "HAR", detail: "In and out" },
  { name: "cURL", detail: "In and out" },
];
</script>

<template>
  <ul class="pi-chips">
    <li v-for="format in formats" :key="format.name" class="pi-chip">
      <span class="pi-chip-body">
        <span class="pi-chip-name">{{ format.name }}</span>
        <span class="pi-chip-detail">{{ format.detail }}</span>
      </span>
    </li>
  </ul>
</template>
