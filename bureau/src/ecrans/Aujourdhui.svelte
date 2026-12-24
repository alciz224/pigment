<script lang="ts">
  // « Aujourd'hui » (ECRANS.md § 4.1) : le moteur donne les cartes, déjà rédigées ; une carte
  // n'existe que s'il y a quelque chose à faire. On les montre, rien de plus.
  import { onMount } from "svelte";
  import { dateLongue } from "../lib/dates";
  import type { Aujourdhui } from "../lib/types";
  import { iconeCarte } from "../lib/icones";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";

  let {
    lire,
    ouvrir,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (ecran: string) => void;
  } = $props();

  let jour = $state<Aujourdhui | null>(null);
  let charge = $state(false);
  const cartes = $derived((jour?.cartes ?? []).map((c) => ({ ...c, Icone: iconeCarte(c.code) })));

  onMount(async () => {
    jour = await lire<Aujourdhui>("/bureau/aujourdhui");
    charge = true;
  });
</script>

{#if jour}
  <header class="bandeau">
    <div>
      <h1>{jour.salutation}</h1>
      <p>
        <CalendarDays size={17} />
        <span>{dateLongue(jour.date)}{#if jour.annee}&nbsp;· année {jour.annee}{/if}</span>
      </p>
    </div>
    {#if jour.cartes.length > 0}
      <div class="resume">
        <span class="resume-nombre">{jour.cartes.length}</span>
        <span>{jour.cartes.length > 1 ? "choses à voir" : "chose à voir"}</span>
      </div>
    {/if}
  </header>

  {#if jour.cartes.length === 0}
    <div class="vide"><CircleCheck size={40} /><p>{jour.rien}</p></div>
  {:else}
    <div class="cartes">
      {#each cartes as c (c.code)}
        <button
          class={["carte", c.importance === "importante" && "importante"]}
          onclick={() => ouvrir(c.ecran)}
          data-carte={c.code}
        >
          <span class="haut">
            <span class="icone-carte"><c.Icone size={22} /></span>
            <span class="nombre">{c.nombre.toLocaleString("fr-FR")}</span>
          </span>
          <span class="nom">{c.titre}</span>
          <span class="phrase">{c.phrase}</span>
          <span class="ouvrir">Ouvrir <ChevronRight size={16} /></span>
        </button>
      {/each}
    </div>
  {/if}
{:else if charge}
  <p class="calme">Impossible de lire les tâches du jour.</p>
{:else}
  <div class="cartes">
    {#each [1, 2, 3] as i (i)}<div class="carte squelette"></div>{/each}
  </div>
{/if}
