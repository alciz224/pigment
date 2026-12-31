<script lang="ts">
  // Une page du dossier (D-115) : notes, bulletins, absences, frais, emploi du temps… Toutes ont la
  // même forme, écrite par le moteur : l'écran la montre, sans savoir de quelle rubrique il s'agit.
  import { onMount } from "svelte";
  import { Lecture } from "../lib/lecture.svelte";
  import { aller, choisir } from "../lib/ecrans.svelte";
  import { icone } from "../lib/icones";
  import type { LignePage, PageDossier } from "../lib/types";
  import Barre from "../composants/Barre.svelte";
  import Ligne from "../composants/Ligne.svelte";
  import Lu from "../composants/Lu.svelte";
  import Info from "@lucide/svelte/icons/info";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { inscription, page, choix }: { inscription: string; page: string; choix: string } = $props();
  const l = new Lecture<PageDossier>(
    () => `/portail/inscriptions/${inscription}/page/${page}${choix ? `?choix=${encodeURIComponent(choix)}` : ""}`,
  );
  // Une autre période se lit : le choix est déjà marqué, l'ancien contenu n'est plus dessous.
  const change = $derived(l.charge && !!choix && !!l.donnees?.choix.length && !l.donnees.choix.some((c) => c.actif && c.code === choix));
  const Icone = $derived(icone(page));
  const ouvrir = (x: LignePage) => x.ouvre && aller({ ecran: "page", inscription, ...x.ouvre });
  // Un montant ne se coupe pas : trop long pour deux colonnes, chaque chiffre prend sa ligne.
  const serre = (p: PageDossier) => p.chiffres.some((c) => c.valeur.split(" ").some((m) => m.length > 10));
  let principal: HTMLElement;
  onMount(() => principal.focus({ preventScroll: true }));
</script>

<Barre revenir />
<main class="page" tabindex="-1" bind:this={principal} aria-busy={l.charge}>
  <Lu {l}>
    {#snippet children(p)}
      <header class="page-tete">
        <span class="fait-icone"><Icone size={22} /></span>
        <div>
          <h1>{p.titre}</h1>
          <p class="sous-titre">{p.eleve}<br />{p.classe}</p>
        </div>
      </header>
      {#if p.choix.length}
        <div class="choix" role="group" aria-label="Choisir">
          {#each p.choix as c (c.code)}
            <button type="button" aria-pressed={change ? c.code === choix : c.actif} onclick={() => choisir(c.code)}>{c.libelle}</button>
          {/each}
        </div>
      {/if}
      {#if change}
        <p class="attente" role="status">Un instant…</p>
      {:else}
        {#if p.phrase}<p class="info"><Info size={20} /><span>{p.phrase}</span></p>{/if}
        {#if p.chiffres.length}
          <dl class={["chiffres", serre(p) && "larges"]}>
            {#each p.chiffres as c (c.titre)}
              <div class={c.ton}><dt>{c.titre}</dt><dd>{c.valeur}{#if c.detail}<small>{c.detail}</small>{/if}</dd></div>
            {/each}
          </dl>
        {/if}
        {#each p.groupes as g, i (i)}
          <section class="groupe" aria-labelledby="groupe-{i}">
            <div class="groupe-tete"><h2 id="groupe-{i}">{g.titre}</h2>{#if g.detail}<p>{g.detail}</p>{/if}</div>
            {#if g.texte}<p class="carte texte">{g.texte}</p>{/if}
            {#if g.lignes.length}
              <ul class="lignes carte">
                {#each g.lignes as ligne, j (j)}
                  <li>
                    {#if ligne.ouvre}
                      <button type="button" class="ligne" onclick={() => ouvrir(ligne)}>
                        <Ligne {ligne} /><ChevronRight size={20} />
                      </button>
                    {:else}
                      <div class="ligne"><Ligne {ligne} /></div>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/each}
        {#if p.vide}<div class="vide"><Icone size={36} /><p>{p.vide}</p></div>{/if}
        {#if p.remarque}<p class="remarque">{p.remarque}</p>{/if}
      {/if}
    {/snippet}
  </Lu>
</main>
