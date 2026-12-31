<script lang="ts">
  // Une page du dossier (D-115) ou du courrier (D-116) : notes, absences, frais, messages, demandes…
  // Toutes ont la même forme, écrite par le moteur : l'écran la montre, sans savoir de quoi elle parle.
  import { onMount } from "svelte";
  import { Lecture } from "../lib/lecture.svelte";
  import { poster } from "../lib/session.svelte";
  import { aller, annoncee, choisir } from "../lib/ecrans.svelte";
  import type { PageDossier } from "../lib/types";
  import Barre from "../composants/Barre.svelte";
  import Icone from "../composants/Icone.svelte";
  import Gestes from "../composants/Gestes.svelte";
  import Ligne from "../composants/Ligne.svelte";
  import Lu from "../composants/Lu.svelte";
  import Tete from "../composants/Tete.svelte";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { inscription, page, choix }: { inscription: string; page: string; choix: string } = $props();
  const l = new Lecture<PageDossier>(
    () =>
      `/portail${inscription ? `/inscriptions/${inscription}` : ""}/page/${page}${choix ? `?choix=${encodeURIComponent(choix)}` : ""}`,
  );
  const dit = annoncee();
  // Un message ouvert est lu (D132) : on le dit au cloud, sans rien demander ; sans réseau, ce sera
  // à la prochaine ouverture.
  let faitLire = false;
  $effect(() => {
    if (!l.donnees?.a_lire || faitLire) return;
    faitLire = true;
    poster(`/portail/messages/${choix}/lu`).catch(() => undefined);
  });
  // Une autre période se lit : le choix est déjà marqué, l'ancien contenu n'est plus dessous.
  const change = $derived(l.charge && !!choix && !!l.donnees?.choix.length && !l.donnees.choix.some((c) => c.actif && c.code === choix));
  // Un montant ne se coupe pas : trop long pour deux colonnes, chaque chiffre prend sa ligne.
  const serre = (p: PageDossier) => p.chiffres.some((c) => c.valeur.split(" ").some((m) => m.length > 10));
  let principal: HTMLElement;
  onMount(() => principal.focus({ preventScroll: true }));
</script>

<Barre revenir />
<main class="page" tabindex="-1" bind:this={principal} aria-busy={l.charge}>
  <Lu {l}>
    {#snippet children(p)}
      <Tete genre={page} titre={p.titre} eleve={p.eleve} classe={p.classe} />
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
        {#if dit}<p class="info fait-dit" role="status"><CircleCheck size={20} /><span><strong>{dit}</strong> {p.phrase}</span></p>
        {:else if p.phrase}<p class="info"><Info size={20} /><span>{p.phrase}</span></p>{/if}
        {#if p.chiffres.length}
          <dl class={["chiffres", serre(p) && "larges"]}>
            {#each p.chiffres as c (c.titre)}
              <div class={c.ton}><dt>{c.titre}</dt><dd>{c.valeur}{#if c.detail}<small>{c.detail}</small>{/if}</dd></div>
            {/each}
          </dl>
        {/if}
        <Gestes gestes={p.gestes.filter((g) => g.principal)} />
        {#each p.groupes as g, i (i)}
          <section class="groupe" aria-labelledby={g.titre ? `groupe-${i}` : undefined}>
            {#if g.titre}<div class="groupe-tete"><h2 id="groupe-{i}">{g.titre}</h2>{#if g.detail}<p>{g.detail}</p>{/if}</div>{/if}
            {#if g.texte}<p class="carte texte">{g.texte}</p>{/if}
            {#if g.lignes.length}
              <ul class="lignes carte">
                {#each g.lignes as ligne, j (j)}
                  <li>
                    {#if ligne.ouvre}
                      <button type="button" class="ligne" onclick={() => ligne.ouvre && aller(ligne.ouvre)}>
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
        {#if p.suite}
          <button type="button" class="ouvrir" disabled={l.charge} onclick={() => p.suite && choisir(p.suite.code)}>{l.charge ? "Un instant…" : p.suite.libelle}</button>
        {/if}
        {#if p.vide}<div class="vide"><Icone genre={page} size={36} /><p>{p.vide}</p></div>{/if}
        {#if p.remarque}<p class="remarque">{p.remarque}</p>{/if}
        <Gestes gestes={p.gestes.filter((g) => !g.principal)} />
      {/if}
    {/snippet}
  </Lu>
</main>
