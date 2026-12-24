<script lang="ts">
  // Un champ : étiquette au-dessus, icône dans le champ, aide en petit dessous.
  import type { Component } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";

  let {
    etiquette,
    icone: Icone,
    aide = "",
    value = $bindable(""),
    ...attributs
  }: {
    etiquette: string;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    icone: Component<any>;
    aide?: string;
    value?: string;
  } & Omit<HTMLInputAttributes, "value"> = $props();
</script>

<label class="champ">
  <span class="etiquette">{etiquette}</span>
  <span class="saisie">
    <Icone size={18} />
    <input bind:value {...attributs} />
  </span>
  {#if aide}<span class="aide-champ">{aide}</span>{/if}
</label>
