<script lang="ts">
  // « Aujourd'hui » (ECRANS.md § 4.1) : le moteur donne les cartes, déjà rédigées ; une carte
  // n'existe que s'il y a quelque chose à faire. On les montre, rien de plus.
  import { onMount } from "svelte";
  import { dateLongue } from "../lib/dates";
  import type { Aujourdhui } from "../lib/types";

  let {
    lire,
    ouvrir,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (ecran: string) => void;
  } = $props();

  let jour: Aujourdhui | null = $state(null);
  let charge = $state(false);

  onMount(async () => {
    jour = await lire<Aujourdhui>("/bureau/aujourdhui");
    charge = true;
  });
</script>

{#if jour}
  <header class="titre">
    <h1>{jour.salutation}</h1>
    <p class="sous-titre">
      {dateLongue(jour.date)}{#if jour.annee}&nbsp;· année {jour.annee}{/if}
    </p>
  </header>

  {#if jour.cartes.length === 0}
    <p class="calme">{jour.rien}</p>
  {:else}
    <div class="cartes">
      {#each jour.cartes as c (c.code)}
        <button
          class={["carte", c.importance === "importante" && "importante"]}
          onclick={() => ouvrir(c.ecran)}
          data-carte={c.code}
        >
          <span class="haut">
            <span class="nom">{c.titre}</span>
            <span class="nombre">{c.nombre.toLocaleString("fr-FR")}</span>
          </span>
          <span class="phrase">{c.phrase}</span>
        </button>
      {/each}
    </div>
  {/if}
{:else if charge}
  <p class="calme">Impossible de lire les tâches du jour.</p>
{:else}
  <p class="calme">Un instant…</p>
{/if}
