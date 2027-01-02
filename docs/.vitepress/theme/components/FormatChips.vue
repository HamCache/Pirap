<script setup lang="ts">
const formats = [
  { name: "OpenAPI", detail: "3.0, 3.1 and 3.2. Swagger 2.0 too" },
  { name: "Postman", detail: "v2.0, v2.1 and v3, with environments" },
  { name: "Insomnia", detail: "v4 and v5" },
  { name: "Bruno", detail: "With OpenCollection" },
  { name: "HAR", detail: "Requests a browser recorded" },
  { name: "cURL", detail: "A command in a file" },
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
