<script lang="ts">
  // « Postes et téléphones » (B38, D-097) : inscrire un appareil et donner son code court, voir
  // qui s'en sert, en retirer un ; trancher les notes d'un téléphone changées ici entre-temps.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranAppareils, GroupeAppareils, LigneAppareil, SaisieEnConflit } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Monitor from "@lucide/svelte/icons/monitor";
  import Server from "@lucide/svelte/icons/server";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import Link2 from "@lucide/svelte/icons/link-2";
  import Ban from "@lucide/svelte/icons/ban";
  import Plus from "@lucide/svelte/icons/plus";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  import Clock from "@lucide/svelte/icons/clock";
  import Info from "@lucide/svelte/icons/info";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Scale from "@lucide/svelte/icons/scale";
  import WifiOff from "@lucide/svelte/icons/wifi-off";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  const icones = { tous: MonitorSmartphone, postes: Monitor, telephones: Smartphone, a_relier: Link2, retires: Ban };
  const genres = { serveur: Server, poste: Monitor, telephone: Smartphone };

  type Panneau = "" | "ajouter" | "renommer" | "retirer";
  let v = $state<EcranAppareils | null>(null);
  let remise = $state<EcranAppareils["remise"]>(null);
  let groupe = $state<GroupeAppareils>("tous");
  let texte = $state("");
  let ouverte = $state("");
  let panneau = $state<Panneau>("");
  let genre = $state<"poste" | "telephone">("poste");
  let nom = $state("");
  let choix = $state<{ saisie: string; choix: string } | null>(null);
  let envoi = $state(false);
  let refus = $state("");
  let attente: ReturnType<typeof setTimeout> | undefined;

  const brut = (t: string) => t.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const carte = $derived(v?.cartes.find((c) => c.groupe === groupe));
  const lignes = $derived(
    (v?.lignes ?? []).filter((l) => l.groupes.includes(groupe) && brut(`${l.nom} ${l.code} ${l.usage}`).includes(brut(texte.trim()))),
  );

  onMount(() => {
    relire();
    return () => clearTimeout(attente);
  });

  function poser(e: EcranAppareils) {
    v = e;
    if (e.remise) remise = e.remise;
    suivre();
  }
  // Un code est montré : l'écran se relit pour dire quand l'appareil s'est relié.
  function suivre() {
    clearTimeout(attente);
    if (!remise || !v) return;
    const etat = v.lignes.find((l) => l.code === remise?.appareil)?.code_donne;
    if (etat === "en_attente") attente = setTimeout(relire, 4000);
    else {
      if (etat === "servi") v.fait = remise.relie;
      else if (etat === "expire") refus = remise.trop_tard;
      remise = null;
    }
  }
  async function relire() {
    const e = await lire<EcranAppareils>("/bureau/appareils");
    if (envoi) return;
    if (e) poser(e);
    else if (remise) attente = setTimeout(relire, 4000);
  }
  async function agir(chemin: string, corps: object) {
    clearTimeout(attente);
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranAppareils>(`/bureau/appareils/${chemin}`, corps);
      fermer();
      ouverte = "";
      remise = null;
      poser(e);
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) return sessionFinie();
      refus = phrase(err);
      choix = null;
      envoi = false;
      relire();
    } finally {
      envoi = false;
    }
  }
  function fermer() {
    panneau = "";
    refus = "";
    choix = null;
  }
  function deplier(l: LigneAppareil) {
    fermer();
    ouverte = ouverte === l.code ? "" : l.code;
  }
  async function montrer(p: Panneau, l?: LigneAppareil) {
    fermer();
    panneau = p;
    nom = l?.nom ?? "";
    if (p === "ajouter") ouverte = "";
    await tick();
    document.querySelector<HTMLInputElement>("#appareil-nom")?.focus();
  }
  function filtrer(g: GroupeAppareils) {
    groupe = g;
    fermer();
    ouverte = "";
  }
  const trancher = (s: SaisieEnConflit) => agir("trancher", { saisie: s.saisie, vu: s.vu, choix: choix?.choix });
</script>

{#snippet champNom(aide: string)}
  <span>
    <label class="etiquette" for="appareil-nom">Son nom</label>
    <span class="saisie"><PenLine size={18} /><input id="appareil-nom" bind:value={nom} placeholder={aide} autocomplete="off" /></span>
  </span>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><MonitorSmartphone size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.peut_gerer}<button class="principal bandeau-bouton" disabled={envoi} onclick={() => montrer("ajouter")}><Plus size={18} /> Ajouter un poste ou un téléphone</button>{/if}
    </div>
  </header>

  {#if remise}
    <section class="personnel-remise appareil-remise" aria-label="Relier l'appareil">
      {#if remise.dessin}
        <svg class="appareil-dessin" viewBox="0 0 {remise.dessin.cote} {remise.dessin.cote}" role="img" aria-label="Image à scanner avec le téléphone" shape-rendering="crispEdges"><path d={remise.dessin.trace} /></svg>
      {:else}
        <span class="pastille-icone"><Monitor size={24} /></span>
      {/if}
      <div>
        <span>Relier <strong>{remise.nom}</strong></span>
        <span class="personnel-remise-aide">{remise.phrase}</span>
        {#if remise.etapes.length}
          <ol class="appareil-etapes">
            {#each remise.etapes as e (e)}<li>{e}</li>{/each}
          </ol>
        {/if}
        <dl class="appareil-codes">
          {#if remise.adresse}<div><dt>Adresse</dt><dd class="appareil-adresse">{remise.adresse}</dd></div>{/if}
          <div><dt>Code</dt><dd><output class="personnel-code">{remise.code}</output></dd></div>
        </dl>
        <span class="personnel-remise-aide"><Clock size={15} /> {remise.limite}</span>
        {#if remise.secours}<span class="personnel-remise-aide"><WifiOff size={15} /> {remise.secours}</span>{/if}
      </div>
      <button type="button" class="secondaire" onclick={() => { remise = null; clearTimeout(attente); }}><X size={17} /> Fermer</button>
    </section>
  {/if}
  {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
  {#if refus && !panneau}<Refus message={refus} />{/if}

  {#each v.conflits as s (s.saisie)}
    <section class="feuille appareil-conflit" aria-label="Notes à trancher">
      <header>
        <Scale size={20} />
        <div><strong>{s.titre}</strong><span class="doux">{s.detail}</span></div>
      </header>
      <table class="appareil-notes">
        <thead><tr><th>Élève</th><th>Sur le téléphone</th><th>Ici, maintenant</th></tr></thead>
        <tbody>
          {#each s.notes as n, i (i)}
            <tr><td>{n.eleve}</td><td><strong>{n.telephone}</strong></td><td><strong>{n.ici}</strong>{#if n.ici_par}<span class="doux"> par {n.ici_par}</span>{/if}</td></tr>
          {/each}
        </tbody>
      </table>
      {#if s.peut_trancher}
        <div class="panneau-actions appareil-choix">
          {#if choix?.saisie === s.saisie}
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (choix = null)}><X size={16} /> Annuler</button>
            <button type="button" class="principal" disabled={envoi} onclick={() => trancher(s)}><Check size={18} /> {choix.choix === "appliquer_appareil" ? "Oui, prendre celles du téléphone" : "Oui, garder celles d'ici"}</button>
          {:else}
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (choix = { saisie: s.saisie, choix: "garder_serveur" })}><Server size={16} /> Garder celles d'ici</button>
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (choix = { saisie: s.saisie, choix: "appliquer_appareil" })}><Smartphone size={16} /> Prendre celles du téléphone</button>
          {/if}
        </div>
      {:else if s.pourquoi}
        <p class="info"><Info size={18} /><span>{s.pourquoi}</span></p>
      {/if}
    </section>
  {/each}

  {#if v.vide}
    <section class="feuille"><div class="vide-liste"><CircleCheck size={34} /><p>{v.vide}</p></div></section>
  {/if}

  {#if v.peut_gerer}
    {#if panneau === "ajouter"}
      <Fenetre fermer={fermer}>
        <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); agir("inscrire", { genre, nom }); }}>
          <header class="entete">
            <span class="pastille-icone"><MonitorSmartphone size={24} /></span>
            <div><h1>Ajouter un appareil</h1><p>Il reçoit un code à recopier, une seule fois.</p></div>
          </header>
          <div class="corps">
            <div class="personnel-roles" role="group" aria-label="Quel appareil ?">
              {#each [["poste", "Un poste", "Un ordinateur du bureau", Monitor], ["telephone", "Un téléphone ou une tablette", "Pour l'appel et les notes", Smartphone]] as const as [g, titre, detail, Icone] (g)}
                <button type="button" class={["personnel-role", genre === g && "choisie"]} aria-pressed={genre === g} onclick={() => (genre = g)}>
                  <Icone size={22} />
                  <span><strong>{titre}</strong><span class="doux">{detail}</span></span>
                </button>
              {/each}
            </div>
            {@render champNom(genre === "poste" ? "Secrétariat, Caisse…" : "Téléphone de M. Barry…")}
            {#if refus}<Refus message={refus} />{/if}
            <div class="panneau-actions">
              <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
              <button class="principal" disabled={envoi || !nom.trim()}><Check size={18} /> {envoi ? "…" : "Ajouter"}</button>
            </div>
          </div>
        </form>
      </Fenetre>
    {/if}

    <ul class="cartes-filtre cartes-impayes personnel-cartes" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        {const Icone = $derived(icones[c.groupe])}
        <li>
          <button class={["carte-filtre", c.groupe === "a_relier" && c.nombre > 0 && "attention", c.groupe === groupe && "actif"]} aria-pressed={c.groupe === groupe} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete"><Icone size={17} /> {c.titre}</span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    <section class="feuille">
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} placeholder="Chercher un appareil ou une personne" autocomplete="off" aria-label="Chercher un appareil" />
        </label>
        {#if texte || groupe !== "tous"}<button class="lien effacer" onclick={() => { texte = ""; filtrer("tous"); }}><FilterX size={16} /> Effacer les filtres</button>{/if}
      </div>
      {#if !lignes.length}
        <div class="vide-liste"><SearchX size={34} /><p>{texte ? "Aucun appareil ne correspond." : carte?.vide}</p></div>
      {:else}
        <ul class="classes-liste personnel-liste" aria-label="Appareils">
          {#each lignes as l (l.code)}
            {const depliee = $derived(ouverte === l.code)}
            {const Icone = $derived(genres[l.genre])}
            <li class="personnel-ligne">
              <button type="button" class="personnel-tete" aria-expanded={depliee} onclick={() => deplier(l)}>
                <span class="appareil-icone"><Icone size={20} /></span>
                <span class="personnel-texte">
                  <strong>{l.nom}</strong>
                  <span>{l.usage}</span>
                </span>
                {#if l.etat}<span class={["pastille", l.etat.ton]}>{l.etat.texte}</span>{/if}
                <span class="appareil-numero">{l.code}</span>
                <span class={["personnel-chevron", depliee && "ouvert"]}><ChevronDown size={18} /></span>
              </button>
              {#if depliee}
                <div class="personnel-detail">
                  <p class="doux">{l.sorte}</p>
                  {#if l.note}<p class="info"><Info size={18} /><span>{l.note}</span></p>{/if}
                  {#if panneau === "renommer"}
                    <form class="appareil-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("renommer", { appareil: l.code, avant: l.nom, nom }); }}>
                      {@render champNom(l.nom)}
                      {#if refus}<Refus message={refus} />{/if}
                      <div class="panneau-actions appareil-choix">
                        <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
                        <button class="principal" disabled={envoi || !nom.trim() || nom.trim() === l.nom}><Check size={18} /> Enregistrer</button>
                      </div>
                    </form>
                  {:else if panneau === "retirer"}
                    <div class="appareil-panneau">
                      <p>{l.retirer}</p>
                      {#if refus}<Refus message={refus} />{/if}
                      <div class="panneau-actions appareil-choix">
                        <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
                        <button type="button" class="principal danger" disabled={envoi} onclick={() => agir("retirer", { appareil: l.code })}><Ban size={18} /> Oui, retirer</button>
                      </div>
                    </div>
                  {:else if l.peut_relier || l.peut_renommer || l.peut_retirer}
                    <div class="panneau-actions appareil-choix">
                      {#if l.peut_relier}<button type="button" class="secondaire" disabled={envoi} onclick={() => agir("code", { appareil: l.code })}><KeyRound size={16} /> Donner un nouveau code</button>{/if}
                      {#if l.peut_renommer}<button type="button" class="secondaire" disabled={envoi} onclick={() => montrer("renommer", l)}><PenLine size={16} /> Changer le nom</button>{/if}
                      {#if l.peut_retirer}<button type="button" class="secondaire" disabled={envoi} onclick={() => montrer("retirer", l)}><Ban size={16} /> Perdu ou volé : retirer…</button>{/if}
                    </div>
                  {/if}
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#if v.refusees.length}
    <details class="feuille droits-groupe appareil-refusees">
      <summary><ChevronDown size={18} /><strong>Saisies refusées ces trente derniers jours</strong><span class="pastille">{v.refusees.length}</span></summary>
      <ul>
        {#each v.refusees as r, i (i)}
          <li><strong>{r.titre}</strong> : {r.raison}<span class="doux">{r.detail}</span></li>
        {/each}
      </ul>
    </details>
  {/if}
{:else}
  <p class="info">Un instant…</p>
{/if}
