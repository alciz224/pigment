<script lang="ts">
  // « Écrire à l'école » (D-116). Le moteur dit ce qu'on peut choisir, puis donne le formulaire tout
  // fait : l'écran le montre et le renvoie rempli. Rien ne se perd si le réseau coupe.
  import { onDestroy, onMount } from "svelte";
  import { Lecture, oublierLesLectures } from "../lib/lecture.svelte";
  import { brouillon, jeter } from "../lib/brouillon.svelte";
  import { effacer, phrase, poster, sansReseau, type Refus as RefusDuCloud } from "../lib/session.svelte";
  import { aller, conclure } from "../lib/ecrans.svelte";
  import type { EcranEcrire } from "../lib/types";
  import Barre from "../composants/Barre.svelte";
  import Champ from "../composants/Champ.svelte";
  import Empeche from "../composants/Empeche.svelte";
  import Icone from "../composants/Icone.svelte";
  import Refus from "../composants/Refus.svelte";
  import Tete from "../composants/Tete.svelte";
  import Zone from "../composants/Zone.svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Info from "@lucide/svelte/icons/info";
  import Phone from "@lucide/svelte/icons/phone";
  import Send from "@lucide/svelte/icons/send";
  import Undo2 from "@lucide/svelte/icons/undo-2";

  let { inscription, objet, cible }: { inscription: string; objet: string; cible: string } = $props();
  const l = new Lecture<EcranEcrire>(() => {
    const q = new URLSearchParams();
    for (const [k, v] of Object.entries({ inscription, objet, cible })) if (v) q.set(k, v);
    return `/portail/ecrire?${q}`;
  });
  const e = $derived(l.donnees);
  const f = $derived(e?.formulaire);
  const quoi = $derived(f ? JSON.stringify([f.inscription, f.objet, f.retrait]) : "");
  const b = $derived(brouillon(quoi));
  const ecrit = $derived(!!b.texte.trim());
  // Le moteur revérifie tout : ici, seulement de quoi ne pas envoyer un formulaire vide.
  const pret = $derived(
    !!f && (!f.texte?.obligatoire || ecrit) && (!f.telephone || !!b.telephone.trim()) && (!f.motifs.length || !!b.motif || ecrit),
  );
  let refus = $state("");
  let coupe = $state(false);
  let envoi = $state(false);
  let la = true;
  let principal: HTMLElement;
  onMount(() => principal.focus({ preventScroll: true }));
  onDestroy(() => (la = false));
  const corriger = () => (refus = "");

  async function envoyer(ev: SubmitEvent) {
    ev.preventDefault();
    if (!f || envoi || !pret) return;
    const [ce, ecrit] = [quoi, b];
    refus = "";
    envoi = true;
    try {
      if (f.retrait) {
        const r = await effacer<{ phrase: string }>(`/portail/demandes/${f.retrait}`);
        oublierLesLectures();
        if (la) conclure(r.phrase);
      } else {
        ecrit.cle ||= f.cle;
        const r = await poster<{ id: string; phrase: string }>("/portail/demandes", {
          inscription: f.inscription,
          objet: {
            ...f.objet,
            ...(f.motifs.length && { motif: ecrit.motif || null }),
            ...(f.telephone && { telephone: ecrit.telephone }),
          },
          contenu: ecrit.texte,
          cle: ecrit.cle,
        });
        jeter(ce);
        oublierLesLectures();
        // Partie ailleurs entre-temps : on ne ramène pas la personne de force.
        if (la) conclure(r.phrase, { ecran: "page", page: "demande", choix: r.id });
      }
    } catch (err) {
      coupe = sansReseau(err);
      refus = phrase(err);
      if ((err as RefusDuCloud).code === "DEMANDE_DEJA_PARTIE") {
        // Le premier texte est arrivé : celui-ci serait une autre demande, avec sa propre clé.
        ecrit.cle = "";
        oublierLesLectures();
        void l.charger();
      }
    } finally {
      envoi = false;
    }
  }
</script>

<Barre revenir />
<main class="page" tabindex="-1" bind:this={principal} aria-busy={l.charge}>
  <Empeche {l} />
  {#if e}
    <Tete genre={e.genre} titre={e.titre} eleve={e.eleve} classe={e.classe} />
    {#if e.choix.length}
      <section class="groupe" aria-labelledby="question">
        <h2 id="question">{e.phrase}</h2>
        <ul class="faits carte">
          {#each e.choix as c, i (i)}
            <li>
              <button type="button" class="fait" onclick={() => c.ouvre && aller(c.ouvre)}>
                <span class="fait-icone"><Icone genre={c.genre} /></span>
                <span class="fait-texte"><strong>{c.titre}</strong>{#if c.detail}<span>{c.detail}</span>{/if}</span>
                <ChevronRight size={20} />
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {:else if f}
      {#if f.sujet}<p class="carte sujet">{f.sujet}</p>{/if}
      {#if e.phrase}<p class="info"><Info size={20} /><span>{e.phrase}</span></p>{/if}
      <form class="ecrire" onsubmit={envoyer} oninput={corriger} novalidate>
        {#if f.motifs.length}
          <div class="champ">
            <span class="etiquette" id="raison">Raison</span>
            <div class="choix" role="group" aria-labelledby="raison">
              {#each f.motifs as m (m.code)}
                <button type="button" aria-pressed={b.motif === m.code} onclick={() => { b.motif = b.motif === m.code ? "" : m.code; corriger(); }}>{m.libelle}</button>
              {/each}
            </div>
          </div>
        {/if}
        {#if f.telephone}
          <Champ etiquette="Nouveau numéro" icone={Phone} bind:value={b.telephone} type="tel" inputmode="tel" autocomplete="tel" />
        {/if}
        {#if f.texte}<Zone {...f.texte} bind:value={b.texte} />{/if}
        {#if refus}
          <Refus message={coupe && !f.retrait ? `${refus} Ce que vous avez écrit reste ici.` : refus} />
        {/if}
        <button type="submit" class="principal" disabled={envoi || !pret}>
          {#if f.retrait}<Undo2 size={20} />{:else}<Send size={20} />{/if}
          {envoi ? "Un instant…" : f.bouton}
        </button>
        {#if f.apres}<p class="remarque">{f.apres}</p>{/if}
      </form>
    {/if}
    <!-- Partie entre-temps, elle ne se renvoie plus : le formulaire s'en va, la raison reste. -->
    {#if refus && !f}<Refus message={refus} />{/if}
    {#if e.vide}<div class="vide"><Icone genre={e.genre} size={36} /><p>{e.vide}</p></div>{/if}
  {:else if l.charge && !l.refus}
    <p class="attente" role="status">Un instant…</p>
  {/if}
</main>
