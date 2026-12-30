<script lang="ts">
  // « Jours sans cours » (B33, D-092). Le moteur écrit les dates en toutes lettres, propose les
  // fêtes et dit ce qui ne compte plus ; l'écran montre et renvoie les dates choisies.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { DemandeJour, DepuisRentree, EcranJours, JourLigne, MotifJour, PropositionJour, Renvoi } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import CalendarOff from "@lucide/svelte/icons/calendar-off";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import PartyPopper from "@lucide/svelte/icons/party-popper";
  import Palmtree from "@lucide/svelte/icons/palmtree";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import School from "@lucide/svelte/icons/school";
  import Megaphone from "@lucide/svelte/icons/megaphone";
  import CloudRain from "@lucide/svelte/icons/cloud-rain";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Sun from "@lucide/svelte/icons/sun";
  import Moon from "@lucide/svelte/icons/moon";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Plus from "@lucide/svelte/icons/plus";
  import Lock from "@lucide/svelte/icons/lock";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
    voulue = null,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
    /** L'année et la rubrique où « Préparer l'année » envoie. */
    voulue?: DepuisRentree | null;
  } = $props();

  const icones = {
    ferie: PartyPopper,
    vacances: Palmtree,
    examen: GraduationCap,
    evenement: School,
    empechement_politique: Megaphone,
    empechement_naturel: CloudRain,
    autre: CalendarOff,
  };

  let v = $state<EcranJours | null>(null);
  let panneau = $state<"" | "declarer" | "modifier" | "retirer" | "proposer">("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  let choisi = $state<JourLigne | null>(null);
  let motif = $state<MotifJour>("ferie");
  let libelle = $state("");
  let debut = $state("");
  let fin = $state("");
  let demi = $state<"" | "matin" | "apres_midi">("");
  let cycle = $state("");
  let proposes = $state<(PropositionJour & { coche: boolean; debut: string; fin: string })[]>([]);

  const exemple = $derived(v?.motifs.find((m) => m.motif === motif)?.exemple ?? "");
  const coches = $derived(proposes.filter((p) => p.coche));

  onMount(() => relire(voulue?.annee ?? null));

  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire(annee: string | null = v?.annee ?? null) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranJours>("/bureau/jours", { annee });
    if (n !== lecture) return;
    charge = false;
    if (e) v = e;
  }
  function fermer() {
    panneau = "";
    choisi = null;
    refus = "";
  }
  async function montrer(p: typeof panneau) {
    panneau = p;
    refus = "";
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function declarer() {
    fermer();
    motif = "ferie";
    libelle = "";
    debut = fin = v?.date_proposee ?? "";
    demi = "";
    cycle = "";
    montrer("declarer");
  }
  function modifier(j: JourLigne) {
    fermer();
    choisi = j;
    motif = j.motif;
    libelle = j.libelle;
    debut = j.date_debut;
    fin = j.date_fin;
    demi = j.demi_journee ?? "";
    cycle = j.cycle ?? "";
    montrer("modifier");
  }
  function proposer() {
    fermer();
    proposes = (v?.propositions ?? []).map((p) => ({ ...p, coche: !!p.date_debut, debut: p.date_debut ?? "", fin: p.date_fin ?? "" }));
    montrer("proposer");
  }
  // La fin suit le début tant qu'elle n'a pas été choisie plus loin.
  function commencer(d: string, avant: string, f: string): string {
    return !f || f === avant || f < d ? d : f;
  }

  async function agir(chemin: string, corps: object) {
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranJours>(chemin, { annee: v?.annee, ...corps });
      fermer();
      v = e;
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
        relire();
      }
    } finally {
      envoi = false;
    }
  }
  const demande = (): DemandeJour => ({ motif, libelle, date_debut: debut, date_fin: fin, demi_journee: demi || null, cycle: cycle || null });
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const versionLue = () => v?.groupes.flatMap((g) => g.jours).find((j) => j.jour === choisi?.jour)?.version ?? choisi?.version;
  const enregistrer = () =>
    panneau === "declarer"
      ? agir("/bureau/jours/declarer", { demande: demande() })
      : agir("/bureau/jours/modifier", { jour: choisi?.jour, version: versionLue(), demande: demande() });
  const retirer = () => agir("/bureau/jours/retirer", { jour: choisi?.jour, version: versionLue() });
  const ajouter = () =>
    agir("/bureau/jours/ajouter", {
      demandes: coches.map((p) => ({ motif: p.motif, libelle: p.libelle, date_debut: p.debut, date_fin: p.fin, demi_journee: p.demi_journee, cycle: p.cycle })),
    });
</script>

{#snippet renvoi(r: Renvoi)}
  {#if r.bouton && visibles.includes(r.ecran)}<button type="button" class="lien jours-lien" onclick={() => ouvrir(r.ecran)}>{r.bouton} <ArrowRight size={16} /></button>{/if}
{/snippet}

{#snippet boutons(texte: string, bloque = false, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#snippet formulaire()}
  <div class="annee-jours jours-motifs" role="group" aria-label="Pourquoi ?">
    {#each v?.motifs ?? [] as m (m.motif)}
      {const Icone = $derived(icones[m.motif])}
      <button type="button" class={["secondaire", motif === m.motif && "choisie"]} aria-pressed={motif === m.motif} onclick={() => (motif = m.motif)}><Icone size={17} /> {m.libelle}</button>
    {/each}
  </div>
  <div>
    <label class="etiquette" for="jour-libelle">Nom</label>
    <span class="saisie"><PenLine size={18} /><input id="jour-libelle" placeholder={`Ex. ${exemple}`} bind:value={libelle} /></span>
  </div>
  <div class="annee-champs">
    <span>
      <label class="etiquette" for="jour-debut">Premier jour</label>
      <span class="saisie"><CalendarDays size={18} /><input id="jour-debut" type="date" min={v?.date_min} max={v?.date_max} value={debut} onchange={(ev) => { const d = ev.currentTarget.value; fin = commencer(d, debut, fin); debut = d; }} /></span>
    </span>
    <span>
      <label class="etiquette" for="jour-fin">Dernier jour</label>
      <span class="saisie"><CalendarDays size={18} /><input id="jour-fin" type="date" min={debut || v?.date_min} max={v?.date_max} bind:value={fin} /></span>
    </span>
  </div>
  <div class="annee-champs">
    <span>
      <span class="etiquette" id="jour-moment">Moment</span>
      <span class="annee-jours segments" role="group" aria-labelledby="jour-moment">
        <button type="button" class={["secondaire", !demi && "choisie"]} aria-pressed={!demi} onclick={() => (demi = "")}>Journée</button>
        <button type="button" class={["secondaire", demi === "matin" && "choisie"]} aria-pressed={demi === "matin"} onclick={() => (demi = "matin")}><Sun size={16} /> Matin</button>
        <button type="button" class={["secondaire", demi === "apres_midi" && "choisie"]} aria-pressed={demi === "apres_midi"} onclick={() => (demi = "apres_midi")}><Moon size={16} /> Après-midi</button>
      </span>
    </span>
    {#if v?.cycles.length}
      <span>
        <label class="etiquette" for="jour-cycle">Pour qui ?</label>
        <span class="saisie">
          <School size={18} />
          <select id="jour-cycle" bind:value={cycle}>
            {#each v.cycles as c (c.libelle)}<option value={c.cycle ?? ""}>{c.libelle}</option>{/each}
          </select>
        </span>
      </span>
    {/if}
  </div>
{/snippet}

{#snippet liste(jours: JourLigne[])}
  <ul class="classes-liste">
    {#each jours as j (j.jour)}
      {const Icone = $derived(icones[j.motif])}
      <li>
        {#if panneau === "modifier" && choisi?.jour === j.jour}
          <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrer(); }}>
            {@render formulaire()}
            {@render boutons("Enregistrer", !libelle.trim() || !debut || !fin)}
          </form>
        {:else}
          <div class="jours-ligne">
            <span class="jours-icone"><Icone size={20} /></span>
            <div>
              <strong>{j.libelle}</strong>
              <span class="jours-dates">{j.dates}</span>
              <span class="doux">{j.detail}</span>
              {#each j.a_savoir as t (t)}<span class="annee-alerte"><Info size={16} /> {t}</span>{/each}
            </div>
            {#if v?.peut_modifier}
              <button class="lien" aria-label={`Modifier ${j.libelle}`} disabled={envoi} onclick={() => modifier(j)}><Pencil size={16} /> Modifier</button>
              <button class="lien danger" aria-label={`Retirer ${j.libelle}`} disabled={envoi} onclick={() => { fermer(); choisi = j; montrer("retirer"); }}><Trash2 size={16} /></button>
            {/if}
          </div>
          {#if panneau === "retirer" && choisi?.jour === j.jour}
            <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); retirer(); }}>
              <p>Il y aura cours normalement, et l'appel sera attendu.</p>
              {@render boutons("Retirer", false, true)}
            </form>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><CalendarOff size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.annees.length}
        <label class="classes-annee">
          <CalendarRange size={17} />
          <select aria-label="Année" value={v.annee} disabled={envoi} onchange={(ev) => { fermer(); relire(ev.currentTarget.value); }}>
            {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
          </select>
        </label>
      {/if}
      {#if v.peut_modifier && !v.vide}<button class="principal bandeau-bouton" disabled={envoi} onclick={declarer}><Plus size={18} /> Déclarer un jour sans cours</button>{/if}
    </div>
  </header>

  {#if v.fait}
    <Fait texte={v.fait} de={v}>
      {#if v.ensuite && visibles.includes(v.ensuite.ecran)}<span class="jours-ensuite">{v.ensuite.phrase} {@render renvoi(v.ensuite)}</span>{/if}
    </Fait>
  {/if}
  {#if v.ferme}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}

  {#if v.vide}
    <div class="vide">
      <CalendarOff size={34} />
      <p>{v.vide.phrase}</p>
      {#if visibles.includes(v.vide.ecran)}<button class="principal annee-ouvrir" onclick={() => v?.vide && ouvrir(v.vide.ecran)}>{v.vide.bouton} <ArrowRight size={18} /></button>{/if}
    </div>
  {:else}
    <section class={["annee-corps", charge && "charge"]} inert={charge && !panneau}>
      {#if v.repos}<p class="info jours-repos"><Info size={18} /><span>{v.repos.phrase}</span>{@render renvoi(v.repos)}</p>{/if}

      {#if v.propositions.length && panneau === "proposer"}
        <Fenetre fermer={fermer}>
          <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); ajouter(); }}>
            <header class="entete">
              <span class="pastille-icone"><Sparkles size={24} /></span>
              <div><h1>Fêtes et vacances à ajouter</h1><p>Vérifier les dates, décocher ce que l'école ne chôme pas.</p></div>
            </header>
            <div class="corps">
              <ul class="jours-proposes">
                <li class="jours-tete" aria-hidden="true"><span></span><span>Premier jour</span><span>Dernier jour</span></li>
                {#each proposes as p, i (i)}
                  {const Icone = $derived(icones[p.motif])}
                  <li class={[!p.coche && "eteinte"]}>
                    <label class="jours-coche"><input type="checkbox" bind:checked={p.coche} /><Icone size={18} /><span><strong>{p.libelle}</strong><span class="doux">{p.detail}</span></span></label>
                    <input type="date" aria-label={`Premier jour de ${p.libelle}`} min={v.date_min} max={v.date_max} value={p.debut} onchange={(ev) => { const d = ev.currentTarget.value; p.fin = commencer(d, p.debut, p.fin); p.debut = d; p.coche = !!d; }} />
                    <input type="date" aria-label={`Dernier jour de ${p.libelle}`} min={p.debut || v.date_min} max={v.date_max} bind:value={p.fin} />
                  </li>
                {/each}
              </ul>
              {@render boutons(coches.length > 1 ? `Ajouter ces ${coches.length} dates` : "Ajouter", !coches.length || coches.some((p) => !p.debut || !p.fin))}
            </div>
          </form>
        </Fenetre>
      {:else if v.propositions.length && panneau !== "declarer"}
        <div class="annee-bloc classes-reprendre">
          <Sparkles size={24} />
          <p>{v.a_ajouter}</p>
          <button class={v.rien ? "principal" : "secondaire"} disabled={envoi} onclick={proposer}>Les voir et les ajouter</button>
        </div>
      {/if}

      {#if panneau === "declarer"}
        <Fenetre fermer={fermer}>
          <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); enregistrer(); }}>
            <header class="entete">
              <span class="pastille-icone"><CalendarOff size={24} /></span>
              <div><h1>Déclarer un jour sans cours</h1><p>À l'avance, le jour même ou après coup.</p></div>
            </header>
            <div class="corps">
              {@render formulaire()}
              {@render boutons("Déclarer", !libelle.trim() || !debut || !fin)}
            </div>
          </form>
        </Fenetre>
      {/if}

      {#each v.groupes as g (g.titre)}
        {#if g.passes}
          <details class="annee-bloc jours-passes" open={v.groupes.length === 1}>
            <summary>{g.titre} <span class="doux">{g.jours.length}</span></summary>
            {@render liste(g.jours)}
          </details>
        {:else}
          <article class="annee-bloc"><h3>{g.titre}</h3>{@render liste(g.jours)}</article>
        {/if}
      {/each}
      {#if v.rien}<div class="vide-liste"><CalendarDays size={34} /><p>{v.rien}</p></div>{/if}
    </section>
  {/if}
{:else}
  <p class="doux">Un instant…</p>
{/if}
