<script lang="ts">
  // « Voir l'emploi du temps » (B19, D-077) : une semaine datée pour une classe, un
  // enseignant, une salle ou soi, avec les changements du jour et les jours sans cours
  // (D-050). Un enseignant y voit aussi la semaine proposée et donne son avis (D-081). Le
  // moteur rédige tout ; l'écran place les cases.
  import { onMount } from "svelte";
  import type { EcranEdt, VoirEdt } from "../lib/types";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarCheck from "@lucide/svelte/icons/calendar-check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import School from "@lucide/svelte/icons/school";
  import UserRound from "@lucide/svelte/icons/user-round";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import Clock from "@lucide/svelte/icons/clock";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Info from "@lucide/svelte/icons/info";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import Send from "@lucide/svelte/icons/send";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import { couleurMatiere } from "../lib/matieres";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranEdt | null>(null);
  let voir = $state<VoirEdt | "">("");
  let cible = $state("");
  let semaine = $state<string | null>(null);
  let charge = $state(false);
  let lecture = 0;
  // La semaine proposée regardée, et l'avis qu'on écrit.
  let proposition = $state<string | null>(null);
  let avis = $state("");
  let envoi = $state(false);
  let refus = $state("");
  let fait = $state("");

  onMount(relire);

  async function relire() {
    const n = ++lecture;
    charge = true;
    const corps: Record<string, unknown> = { voir: voir || null, semaine, proposition };
    if (voir === "classe") corps.classe = cible || null;
    if (voir === "enseignant") corps.enseignant = cible || null;
    if (voir === "salle") corps.salle = cible || null;
    const e = await lire<EcranEdt>("/bureau/edt", { vue: corps });
    if (n !== lecture) return;
    charge = false;
    if (!e) return;
    v = e;
    voir = e.voir;
    cible = (e.voir === "classe" ? e.classe : e.voir === "enseignant" ? e.enseignant : e.voir === "salle" ? e.salle : null) ?? "";
    semaine = e.lundi;
    proposition = e.proposition;
  }
  function proposer(x: string | null) {
    proposition = x;
    refus = "";
    fait = "";
    relire();
  }
  async function donner() {
    envoi = true;
    refus = "";
    fait = "";
    try {
      await moteur.appeler("/bureau/emploi_du_temps/donner_avis", { version: proposition, texte: avis });
      avis = "";
      fait = "Avis envoyé : la direction va le lire et vous répondre ici.";
      await relire();
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
  function regarder(x: VoirEdt) {
    voir = x;
    fait = "";
    cible = "";
    relire();
  }
  function aller(d: string | null) {
    semaine = d;
    relire();
  }
  const liste = $derived(v ? (voir === "classe" ? v.classes : voir === "enseignant" ? v.enseignants : voir === "salle" ? v.salles : []) : []);
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><CalendarDays size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if fait}<Fait texte={fait} de={fait} />{/if}

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    <div class="edt-outils">
      <div class="ecrire-publics segments edt-voir" role="group" aria-label="Voir">
        {#each v.choix_voir as c (c.voir)}
          <button class={["ecrire-public", voir === c.voir && "actif"]} aria-pressed={voir === c.voir} onclick={() => regarder(c.voir)}>
            {#if c.voir === "moi"}<CalendarCheck size={16} />{:else if c.voir === "classe"}<School size={16} />{:else if c.voir === "enseignant"}<UserRound size={16} />{:else}<DoorOpen size={16} />{/if}
            {c.libelle}
          </button>
        {/each}
      </div>
      {#if liste.length}
        <label class="saisie edt-cible">
          {#if voir === "classe"}<School size={18} />{:else if voir === "enseignant"}<UserRound size={18} />{:else}<DoorOpen size={18} />{/if}
          <select id="cible-edt" bind:value={cible} onchange={relire} aria-label="Qui regarder">
            {#each liste as c (c.id)}<option value={c.id}>{c.libelle}</option>{/each}
          </select>
        </label>
      {/if}
      {#if !v.proposition}<div class="edt-semaine">
        <button class="secondaire" onclick={() => aller(v!.precedente)} aria-label="Semaine précédente"><ChevronLeft size={18} /></button>
        <button class="secondaire" disabled={v.cette_semaine} onclick={() => aller(null)}>Cette semaine</button>
        <button class="secondaire" onclick={() => aller(v!.suivante)} aria-label="Semaine suivante"><ChevronRight size={18} /></button>
      </div>{/if}
    </div>

    {#each v.propositions as x (x.version)}
      <div class="edt-proposee">
        <CalendarClock size={22} />
        <span class="ev-texte"><span class="ev-titre">{x.libelle}</span><span class="doux">{x.detail}</span></span>
        {#if v.proposition === x.version}
          <button class="secondaire" onclick={() => proposer(null)}>Revenir à l'actuelle</button>
        {:else}
          <button class="principal" onclick={() => proposer(x.version)}>Regarder</button>
        {/if}
      </div>
    {/each}

    {#if v.version || v.changements}
      <p class="edt-infos">
        {#if v.version}<span class="doux"><BookOpen size={15} /> {v.version}</span>{/if}
        {#if v.changements}<span class="pastille attention"><Repeat size={14} /> {v.changements}</span>{/if}
      </p>
    {/if}

    <section class={["feuille edt", charge && "charge"]}>
      <div class="edt-grille" style:--jours={v.jours.length}>
        <div class="edt-coin"><Clock size={16} /></div>
        {#each v.jours as j (j.date)}
          <div class={["edt-jour", j.aujourd_hui && "aujourdhui", j.sans_cours && "ferme"]}>
            <strong>{j.libelle}</strong>
            {#if j.aujourd_hui}<span class="pastille bon">Aujourd'hui</span>{/if}
            {#if j.sans_cours}<small>{j.sans_cours}</small>{/if}
          </div>
        {/each}
        {#each v.rangees as r (r.heures)}
          <div class="edt-heures">{r.heures}</div>
          {#each r.cases as cases, i (v.jours[i].date)}
            <div class={["edt-case", v.jours[i].aujourd_hui && "aujourdhui", v.jours[i].sans_cours && "ferme"]}>
              {#each cases as c, k (k)}
                <div class={["edt-seance", couleurMatiere(c.matiere), c.ton, c.barree && "barree"]}>
                  <strong class="edt-matiere">{c.matiere}</strong>
                  <span class="edt-detail">{c.detail}</span>
                  {#if c.salle}<span class="edt-salle"><MapPin size={13} /> {c.salle}</span>{/if}
                  {#if c.etat}<span class={["pastille", c.ton]}>{c.etat}</span>{/if}
                  {#if c.note}<small class="doux">{c.note}</small>{/if}
                </div>
              {/each}
            </div>
          {/each}
        {/each}
      </div>
      {#if v.vide}
        <div class="vide-liste"><CalendarDays size={34} /><p>{v.vide}</p></div>
      {/if}
    </section>

    {#if v.proposition || v.avis.length}
      <section class="feuille publier-bloc edt-avis" aria-label="Votre avis">
        <h2><MessageSquare size={19} /> Votre avis</h2>
        {#if v.avis.length}
          <ul class="publier-avis">
            {#each v.avis as a, i (i)}
              <li>
                <div class="publier-tete"><span>{a.texte}</span><span class={["pastille", a.ton]}>{a.etat}</span></div>
                {#if a.reponse}<p class="publier-reponse">{a.reponse}</p>{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if v.proposition}
          <form onsubmit={(e) => { e.preventDefault(); if (avis.trim()) donner(); }}>
            <textarea id="avis-edt" bind:value={avis} aria-label="Écrire votre avis" placeholder="Ce qui vous convient, ou ce qu'il faudrait changer"></textarea>
            {#if refus}<Refus message={refus} />{/if}
            <button class="principal" disabled={!avis.trim() || envoi}><Send size={17} /> {envoi ? "…" : "Envoyer l'avis"}</button>
          </form>
        {/if}
      </section>
    {/if}
  {/if}
{/if}
