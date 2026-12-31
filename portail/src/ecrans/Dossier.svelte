<script lang="ts">
  // Tout le dossier d'un élève (D-115) : ses rubriques, puis ses autres années.
  import { onMount } from "svelte";
  import { Lecture } from "../lib/lecture.svelte";
  import { aller } from "../lib/ecrans.svelte";
  import type { Dossier } from "../lib/types";
  import Barre from "../composants/Barre.svelte";
  import Fait from "../composants/Fait.svelte";
  import Gestes from "../composants/Gestes.svelte";
  import Lu from "../composants/Lu.svelte";
  import School from "@lucide/svelte/icons/school";
  import History from "@lucide/svelte/icons/history";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { inscription }: { inscription: string } = $props();
  const l = new Lecture<Dossier>(() => `/portail/inscriptions/${inscription}/dossier`);
  let principal: HTMLElement;
  onMount(() => principal.focus({ preventScroll: true }));
</script>

<Barre revenir />
<main class="page" tabindex="-1" bind:this={principal} aria-busy={l.charge}>
  <Lu {l}>
    {#snippet children(d)}
      <header>
        <h1>{d.nom_affiche}</h1>
        <p class="classe">{d.classe}</p>
        <p class="ecole"><School size={16} /><span>{d.ecole}</span></p>
      </header>
      {#if d.situation}<p class="situation">{d.situation}</p>{/if}
      {#if d.rubriques.length}
        <ul class="faits carte">
          {#each d.rubriques as f (f.genre)}<Fait fait={f} {inscription} />{/each}
        </ul>
      {:else}
        <p class="situation">L'école n'a encore rien à montrer ici.</p>
      {/if}
      <Gestes gestes={d.gestes} />
      {#if d.annees.length}
        <section class="groupe" aria-labelledby="annees">
          <h2 id="annees">Ses autres années</h2>
          <ul class="faits carte">
            {#each d.annees as a (a.inscription)}
              <li>
                <button type="button" class="fait" onclick={() => aller({ ecran: "dossier", inscription: a.inscription })}>
                  <span class="fait-icone"><History size={20} /></span>
                  <span class="fait-texte"><strong>{a.titre}</strong><span>{a.ecole}</span>{#if a.detail}<span class="reste">{a.detail}</span>{/if}</span>
                  <ChevronRight size={20} />
                </button>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {/snippet}
  </Lu>
</main>
