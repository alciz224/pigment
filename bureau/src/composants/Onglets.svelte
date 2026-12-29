<script lang="ts" generics="T extends string">
  // Les rubriques d'un écran (D-104) : une barre, la rubrique ouverte en bleu plein. Les cartes
  // de filtre (D-064), elles, comptent et filtrent une liste.
  import type { Component } from "svelte";

  let {
    onglets,
    icones,
    titre,
    disabled = false,
    aller,
  }: {
    onglets: { onglet: T; libelle: string; detail: string; ton: string; actif: boolean }[];
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    icones: Record<T, Component<any>>;
    titre: string;
    disabled?: boolean;
    aller: (onglet: T) => void;
  } = $props();
</script>

<ul class="onglets" aria-label={titre}>
  {#each onglets as o (o.onglet)}
    {const Icone = $derived(icones[o.onglet])}
    <li>
      <button class={["onglet", o.actif && "actif"]} aria-pressed={o.actif} {disabled} onclick={() => aller(o.onglet)}>
        <Icone size={18} />
        <span>{o.libelle}<small class={o.ton}>{o.detail}</small></span>
      </button>
    </li>
  {/each}
</ul>
