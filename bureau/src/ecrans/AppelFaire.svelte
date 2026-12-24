<script lang="ts">
  // « Faire l'appel » (ECRANS.md § 5.1, B2 D-060) : la liste des classes du jour donnée par le
  // moteur, puis la feuille, tout le monde présent par défaut ; on ne touche que les absents et
  // les retards. Le moteur choisit le moment et ce qu'il faut renvoyer (`envoi`).
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import { dateLongue } from "../lib/dates";
  import type {
    AppelsDuJour,
    BilanAppel,
    ClasseAAppeler,
    DemiJournee,
    FeuilleDAppel,
    LigneDAppel,
    Manquant,
  } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Clock from "@lucide/svelte/icons/clock";
  import Lock from "@lucide/svelte/icons/lock";
  import Ban from "@lucide/svelte/icons/ban";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import Users from "@lucide/svelte/icons/users";
  import CheckCheck from "@lucide/svelte/icons/check-check";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  type Choix = "present" | "absent" | "retard";
  const NOMS: Record<DemiJournee, string> = {
    matin: "Matin",
    apres_midi: "Après-midi",
    journee: "Journée",
  };
  const MINUTES = [5, 10, 15, 30];

  let liste = $state<AppelsDuJour | null>(null);
  let choisie = $state<ClasseAAppeler | null>(null);
  let feuille = $state<FeuilleDAppel | null>(null);
  let saisie = $state<Record<string, { etat: Choix; minutes: number }>>({});
  let envoi = $state(false);
  let refus = $state("");
  let fait = $state("");
  let refusLignes = $state<Record<string, string>>({});

  // Le moment affiché a déjà son appel : l'enregistrer de nouveau le corrige.
  const dejaFait = $derived(
    !!feuille?.moments.find((m) => m.demi_journee === feuille?.demi_journee)?.fait,
  );
  const touches = $derived(
    feuille ? feuille.lignes.filter((l) => modifiable(l) && saisie[l.inscription]?.etat !== "present").length : 0,
  );

  onMount(async () => {
    const l = await lire<AppelsDuJour>("/bureau/classes_a_appeler");
    // Une seule classe : elle s'ouvre directement (ECRANS.md § 5.1), sans montrer la liste.
    if (l && l.lignes.length === 1) await ouvrir(l.lignes[0]);
    liste = l;
  });

  function modifiable(l: LigneDAppel) {
    return l.etat !== "exclu" && l.etat !== "depart";
  }

  async function ouvrir(c: ClasseAAppeler, demi?: DemiJournee) {
    choisie = c;
    refus = "";
    if (!demi) fait = "";
    refusLignes = {};
    const f = await lire<FeuilleDAppel>("/bureau/feuille_d_appel", {
      classe: c.classe,
      attribution: c.attribution,
      demi_journee: demi ?? null,
    });
    if (!f) return;
    feuille = f;
    saisie = Object.fromEntries(
      f.lignes.map((l) => [
        l.inscription,
        {
          etat: (l.etat === "absent" || l.etat === "retard" ? l.etat : "present") as Choix,
          minutes: l.minutes_retard ?? 5,
        },
      ]),
    );
  }

  async function revenir() {
    feuille = null;
    choisie = null;
    fait = "";
    liste = await lire<AppelsDuJour>("/bureau/classes_a_appeler");
  }

  function manquants(f: FeuilleDAppel): Manquant[] {
    return f.lignes.flatMap((l): Manquant[] => {
      // Un départ déjà signalé repart tel quel (sinon l'appel le retirerait).
      if (l.etat === "depart")
        return [
          {
            inscription: l.inscription,
            type: "depart_anticipe",
            heure_depart: l.heure_depart,
            commentaire: l.commentaire,
          },
        ];
      if (l.etat === "exclu") return [];
      const s = saisie[l.inscription];
      if (s.etat === "absent")
        return [{ inscription: l.inscription, type: "absence", commentaire: l.commentaire }];
      if (s.etat === "retard")
        return [
          {
            inscription: l.inscription,
            type: "retard",
            minutes_retard: s.minutes,
            commentaire: l.commentaire,
          },
        ];
      return [];
    });
  }

  async function enregistrer() {
    if (!feuille?.envoi || !choisie) return;
    envoi = true;
    refus = "";
    fait = "";
    refusLignes = {};
    try {
      const bilan = await moteur.appeler<BilanAppel>("/bureau/assiduite/faire_l_appel", {
        demande: { ...feuille.envoi, manquants: manquants(feuille) },
      });
      const lignes = Object.fromEntries(bilan.refus.map((r) => [r.inscription, r.message]));
      const demi = feuille.envoi.demi_journee;
      fait = `Appel du ${NOMS[demi].toLowerCase()} enregistré.`;
      // La feuille se relit : le moteur propose le moment suivant.
      await ouvrir(choisie);
      fait = `Appel du ${NOMS[demi].toLowerCase()} enregistré.`;
      refusLignes = lignes;
    } catch (e) {
      if (finie(e)) sessionFinie();
      else refus = phrase(e);
    } finally {
      envoi = false;
    }
  }

  function initiales(nom: string) {
    const [a = "", b = ""] = nom.replace(/\s*\(\d+\)$/, "").split(/\s+/);
    return (a.charAt(0) + b.charAt(0)).toUpperCase();
  }
</script>

{#if feuille && choisie}
  <header class="bandeau">
    <div>
      <h1>{feuille.classe}{#if choisie.matiere}&nbsp;· {choisie.matiere}{/if}</h1>
      <p><CalendarDays size={17} /><span>{dateLongue(feuille.date)}</span></p>
    </div>
    {#if liste && liste.lignes.length > 1}
      <button class="retour" onclick={revenir}><ArrowLeft size={17} /><span>Les classes</span></button>
    {/if}
  </header>

  <div class="moments" role="tablist" aria-label="Moments de la journée">
    {#each feuille.moments as m (m.demi_journee)}
      <button
        role="tab"
        aria-selected={feuille.demi_journee === m.demi_journee}
        class={["moment", feuille.demi_journee === m.demi_journee && "actif"]}
        onclick={() => choisie && ouvrir(choisie, m.demi_journee)}
      >
        {#if m.ferme}<Lock size={16} />{:else if m.fait}<CircleCheck size={16} />{:else}<Clock size={16} />{/if}
        <span>{NOMS[m.demi_journee]}</span>
        {#if m.fait}<small>{m.fait}</small>{:else if m.ferme}<small>Pas de cours</small>{/if}
      </button>
    {/each}
  </div>

  {#if fait}<p class="succes" role="status"><CircleCheck size={18} /><span>{fait}</span></p>{/if}
  {#if refus}<Refus message={refus} />{/if}

  {#if !feuille.ouvert}
    <div class="vide"><Lock size={40} /><p>{feuille.resume}</p></div>
  {:else}
    <section class="feuille">
      <div class="feuille-tete">
        <Users size={18} />
        <span>{feuille.resume}</span>
        {#if feuille.envoi?.moment}
          <span class="etiquette-douce">
            {feuille.envoi.moment === "debut" ? "Premier appel" : "Appel de fin de journée"}
          </span>
        {/if}
      </div>
      <ul class="eleves">
        {#each feuille.lignes as l (l.inscription)}
          <li class={["eleve", !modifiable(l) && "fige", saisie[l.inscription] && saisie[l.inscription].etat !== "present" && saisie[l.inscription].etat]} data-eleve={l.nom_affiche}>
            <span class="avatar-eleve">{initiales(l.nom_affiche)}</span>
            <span class="nom-eleve">
              {l.nom_affiche}
              {#if l.justifiee}<small class="justifiee">justifiée</small>{/if}
              {#if refusLignes[l.inscription]}<small class="refus-ligne">{refusLignes[l.inscription]}</small>{/if}
            </span>
            {#if l.etat === "exclu"}
              <span class="etat-fixe"><Ban size={16} /> Exclu ce jour</span>
            {:else if l.etat === "depart"}
              <span class="etat-fixe"><DoorOpen size={16} /> Parti{#if l.heure_depart}&nbsp;à {l.heure_depart.slice(0, 5)}{/if}</span>
            {:else if saisie[l.inscription]}
              <div class="choix" role="group" aria-label={`État de ${l.nom_affiche}`}>
                {#each [["present", "Présent"], ["absent", "Absent"], ["retard", "Retard"]] as [code, nom] (code)}
                  <button
                    class={["option", code, saisie[l.inscription].etat === code && "choisi"]}
                    aria-pressed={saisie[l.inscription].etat === code}
                    onclick={() => (saisie[l.inscription].etat = code as Choix)}>{nom}</button
                  >
                {/each}
              </div>
              {#if saisie[l.inscription].etat === "retard"}
                <div class="minutes" role="group" aria-label="Minutes de retard">
                  {#each MINUTES as n (n)}
                    <button class={[saisie[l.inscription].minutes === n && "choisi"]} onclick={() => (saisie[l.inscription].minutes = n)}>{n} min</button>
                  {/each}
                </div>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
      <div class="barre-envoi">
        <span class="doux">
          {touches === 0 ? "Tout le monde est présent." : `${touches} élève${touches > 1 ? "s" : ""} à signaler.`}
        </span>
        <button class="principal" disabled={envoi} onclick={enregistrer}>
          <CheckCheck size={19} />
          <span>{envoi
            ? "Un instant…"
            : dejaFait
              ? "Corriger l'appel"
              : touches === 0
                ? "Tout le monde est là"
                : "Enregistrer l'appel"}</span>
        </button>
      </div>
    </section>
  {/if}
{:else if liste}
  <header class="bandeau">
    <div>
      <h1>Faire l'appel</h1>
      <p><CalendarDays size={17} /><span>{dateLongue(liste.date)}</span></p>
    </div>
  </header>
  {#if refus}<Refus message={refus} />{/if}
  <p class="resume-ligne">{liste.resume}</p>
  {#if liste.lignes.length === 0}
    <div class="vide"><CircleCheck size={40} /><p>{liste.resume}</p></div>
  {:else}
    <div class="classes">
      {#each liste.lignes as c (c.classe + (c.attribution ?? ""))}
        <button class={["classe-tuile", c.a_faire && "a-faire"]} onclick={() => ouvrir(c)} data-classe={c.classe_nom}>
          <span class="icone-carte"><ClipboardCheck size={22} /></span>
          <span class="classe-nom">{c.classe_nom}</span>
          {#if c.matiere}<span class="doux">{c.matiere}</span>{/if}
          <span class={["pastille", c.a_faire ? "attention" : "bon"]}>
            {#if c.a_faire}<Clock size={14} />{:else}<CircleCheck size={14} />{/if}{c.phrase}
          </span>
        </button>
      {/each}
    </div>
  {/if}
{:else}
  <div class="cartes">
    {#each [1, 2, 3] as i (i)}<div class="carte squelette"></div>{/each}
  </div>
{/if}
