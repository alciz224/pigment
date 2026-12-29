<script lang="ts">
  // « Arrêtés à valider » (B10, D-068) : les arrêtés de caisse remis, leur écart et son
  // commentaire ; « Valider » les fige (D69). Un arrêté dont la caisse a changé est signalé à
  // refaire par le caissier. Le moteur rédige tout.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ArretesAValider } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Lock from "@lucide/svelte/icons/lock";
  import Banknote from "@lucide/svelte/icons/banknote";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import User from "@lucide/svelte/icons/user";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let v = $state<ArretesAValider | null>(null);
  let refus = $state("");
  let envoi = $state("");

  onMount(async () => (v = await lire<ArretesAValider>("/bureau/arretes")));

  async function valider(arrete: string, version: number) {
    envoi = arrete;
    refus = "";
    try {
      v = await moteur.appeler<ArretesAValider>("/bureau/arretes/valider", { arrete, version });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = "";
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ShieldCheck size={17} /><span>{v.resume}</span></p>
    </div>
  </header>
  {#if v.bloque}
    <div class="vide"><TriangleAlert size={34} /><p>{v.bloque}</p></div>
  {:else}
    <ul class="cartes-caisse" aria-label="Les arrêtés">
      {#each v.cartes as k, i (k.titre)}
        <li class={["carte-caisse", k.ton]}>
          <span class="carte-caisse-tete">
            {#if i === 0}<Lock size={17} />{:else if i === 1}<TriangleAlert size={17} />{:else if i === 2}<RotateCcw size={17} />{:else}<Banknote size={17} />{/if}
            {k.titre}
          </span>
          <span class="carte-caisse-valeur">{k.valeur}</span>
          <span class="carte-caisse-detail">{k.detail}</span>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus}<Refus message={refus} />{/if}

    {#if v.vide}
      <div class="vide"><CircleCheck size={34} /><p>{v.vide}</p></div>
    {:else}
      <div class="arretes">
        {#each v.a_valider as a (a.arrete)}
          <article class="formulaire arrete" aria-label={`Arrêté de ${a.caissier}`}>
            <header class="entete">
              <span class="pastille-icone"><User size={24} /></span>
              <div>
                <h1>{a.caissier}</h1>
                <p>{a.jour} · {a.recus}</p>
              </div>
            </header>
            <div class="corps">
              <dl class="arrete-chiffres">
                <div><dt>Attendues</dt><dd>{a.attendues}</dd></div>
                <div><dt>Comptées</dt><dd>{a.comptees}</dd></div>
              </dl>
              {#if a.autres}<p class="doux">{a.autres}</p>{/if}
              <p class={["message-arrete", a.ton]}>
                {#if a.ton === "bon"}<CircleCheck size={18} />{:else}<TriangleAlert size={18} />{/if}
                {a.ecart}
              </p>
              {#if a.commentaire}
                <p class="arrete-commentaire"><MessageSquare size={17} /> « {a.commentaire} »</p>
              {/if}
              {#if a.a_refaire}
                <p class="arrete-refaire"><RotateCcw size={17} /> {a.a_refaire}</p>
              {/if}
              <button class="principal" disabled={!!a.a_refaire || envoi === a.arrete} onclick={() => valider(a.arrete, a.version)}>
                <ShieldCheck size={18} /> Valider l'arrêté
              </button>
            </div>
          </article>
        {/each}
      </div>
    {/if}

    {#if v.valides.length}
      <section class="valides" aria-label="Déjà validés">
        <h2>Déjà validés</h2>
        {#each v.valides as a (a.arrete)}
          <div class="valide-ligne">
            <span class="ev-texte">
              <span class="ev-titre">{a.caissier} · {a.jour}</span>
              <span class="doux">{a.validation}</span>
            </span>
            <span class={["pastille", a.ton]}>{a.ecart}</span>
          </div>
        {/each}
      </section>
    {/if}
  {/if}
{/if}
