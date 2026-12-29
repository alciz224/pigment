<script lang="ts">
  // « Clôturer la période » (B27, D-086). Le moteur dit ce qui manque et ce que fera chaque
  // bouton ; l'écran montre et confirme (la clôture ne se défait pas d'un clic).
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ClasseCloture, EcranCloture, GroupeCloture } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import { regarder } from "./Moyennes.svelte";
  import FileCheck from "@lucide/svelte/icons/file-check";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import School from "@lucide/svelte/icons/school";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import LockOpen from "@lucide/svelte/icons/lock-open";
  import Lock from "@lucide/svelte/icons/lock";
  import FileX from "@lucide/svelte/icons/file-x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ChartColumn from "@lucide/svelte/icons/chart-column";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranCloture | null>(null);
  let periode = $state("");
  let groupe = $state<GroupeCloture>("toutes");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let confirme = $state(false);
  // La classe dont on écrit le motif de réouverture.
  let aRouvrir = $state("");
  let motif = $state("");
  let lecture = 0;

  onMount(relire);

  // Une réponse tardive ne ferme pas ce qui vient d'être ouvert (E-124).
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranCloture>("/bureau/cloture", { vue: { periode: periode || null, groupe } });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranCloture) {
    v = e;
    periode = e.periode ?? "";
  }
  function fermer() {
    confirme = false;
    aRouvrir = "";
    motif = "";
    refus = "";
  }
  function changerPeriode() {
    groupe = "toutes";
    fermer();
    relire();
  }
  function filtrer(g: GroupeCloture) {
    groupe = g;
    fermer();
    relire();
  }
  async function agir(chemin: string, corps: object) {
    // La réponse d'une lecture encore en route serait plus vieille que l'action.
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranCloture>(chemin, corps);
      fermer();
      groupe = "toutes";
      poser(e);
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre tout de suite, sous le refus.
        relire();
      }
    } finally {
      envoi = false;
    }
  }
  const cloturer = () => agir("/bureau/cloture/cloturer", { periode, manquantes_vues: v?.a_cloturer?.manquantes_vues ?? 0 });
  const rouvrir = () => agir("/bureau/cloture/rouvrir", { periode, classe: aRouvrir, motif });
  const terminer = (c: ClasseCloture) => agir("/bureau/cloture/terminer", { periode, reouverture: c.en_cours?.reouverture });
  async function demander(c: ClasseCloture) {
    fermer();
    aRouvrir = c.classe;
    await tick();
    document.querySelector<HTMLInputElement>("#motif-reouverture")?.focus();
  }
  function moyennes(c: ClasseCloture) {
    regarder(c.classe, periode);
    ouvrir("notes.moyennes");
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><FileCheck size={17} /><span>{v.resume || v.bloque}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !confirme && !aRouvrir}<Refus message={refus} />{/if}

    <div class="outils conduite-cadre">
      <label class="saisie conduite-periode">
        <CalendarRange size={18} />
        <select id="periode-cloture" bind:value={periode} onchange={changerPeriode} disabled={envoi} aria-label="Période">
          {#each v.periodes as p (p.periode)}<option value={p.periode}>{p.libelle}</option>{/each}
        </select>
      </label>
      {#if v.a_cloturer && !confirme}
        <button class="principal cloture-bouton" onclick={() => { fermer(); confirme = true; }}><Lock size={18} /> Clôturer…</button>
      {/if}
    </div>

    {#if confirme && v.a_cloturer}
      <section class="formulaire cloture-confirmer" aria-label="Clôturer la période">
        <header class="entete">
          <span class="pastille-icone"><Lock size={24} /></span>
          <div>
            <h1>Clôturer cette période ?</h1>
            <p>{v.periodes.find((p) => p.periode === v?.periode)?.libelle}</p>
          </div>
        </header>
        <div class="corps">
          <ul class="cloture-savoir">{#each v.a_cloturer.a_savoir as s (s)}<li>{s}</li>{/each}</ul>
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Pas maintenant</button>
            <button class="principal" disabled={envoi || charge} onclick={cloturer}><Check size={18} /> {envoi ? "Les bulletins se font…" : v.a_cloturer.bouton}</button>
          </div>
        </div>
      </section>
    {:else}
      <p class="info">{#if v.cloturee}<Lock size={18} />{:else}<Info size={18} />{/if}<span>{v.nature}</span></p>
    {/if}

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} disabled={envoi} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "toutes"}<School size={17} />{:else if c.groupe === "a_completer"}<Hourglass size={17} />{:else if c.groupe === "pretes"}<CircleCheck size={17} />{:else if c.groupe === "rouvertes"}<LockOpen size={17} />{:else}<FileX size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    <section class={["feuille", charge && "charge"]}>
      {#if v.vide}
        <div class="vide-liste">
          <CircleCheck size={34} />
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={() => filtrer("toutes")}>Toutes les classes</button>{/if}
        </div>
      {:else}
        <ul class="absent-lignes">
          {#each v.classes as c (c.classe)}
            <li class="absent-ligne cloture-classe">
              <div class="absent-tete">
                <span class="ev-texte">
                  <strong>{c.libelle}</strong>
                  {#if c.en_cours}<span class="absent-cours a-regler"><LockOpen size={15} /> {c.en_cours.phrase}</span>{/if}
                  {#each c.manques as m (m)}<span class="absent-cours a-regler"><TriangleAlert size={15} /> {m}</span>{/each}
                  {#each c.infos as i (i)}<span class="doux absent-quand"><Info size={15} /> {i}</span>{/each}
                </span>
                <span class={["pastille", c.ton]}>{c.etat}</span>
              </div>
              {#if aRouvrir === c.classe}
                <form class="panneau-suivi" onsubmit={(ev) => { ev.preventDefault(); rouvrir(); }}>
                  <h3>Rouvrir {c.libelle} ?</h3>
                  <ul class="cloture-savoir">{#each v.rouvrir_a_savoir as s (s)}<li>{s}</li>{/each}</ul>
                  <div>
                    <label for="motif-reouverture">Motif</label>
                    <input id="motif-reouverture" bind:value={motif} autocomplete="off" placeholder="Une note oubliée en mathématiques" />
                  </div>
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
                    <button class="principal" disabled={envoi || !motif.trim()}><LockOpen size={16} /> {envoi ? "…" : "Rouvrir la classe"}</button>
                  </div>
                </form>
              {:else}
                <div class="absent-actions">
                  {#if c.peut_terminer}
                    <button class="principal" disabled={envoi} onclick={() => terminer(c)}><Check size={16} /> {envoi ? "…" : "Terminer et refaire les bulletins"}</button>
                  {/if}
                  {#if visibles.includes("notes.moyennes")}
                    <button class="secondaire" onclick={() => moyennes(c)}><ChartColumn size={16} /> Voir les moyennes</button>
                  {/if}
                  {#if c.peut_rouvrir}
                    <button class="secondaire" disabled={envoi} onclick={() => demander(c)}><LockOpen size={16} /> Rouvrir</button>
                  {/if}
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}
{/if}
