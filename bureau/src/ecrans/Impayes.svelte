<script lang="ts">
  // « Impayés » (B11, D-069) : les élèves en retard, ce qui s'applique (D68), les dérogations,
  // et de quoi agir — encaisser, ouvrir la fiche, écrire au tuteur, déroger. Les années passées
  // montrent les arriérés (D143, D-033). Le moteur rédige tout ; l'écran ne calcule rien.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranImpayes, GroupeImpaye, LigneImpaye, Consequence } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Avatar from "../composants/Avatar.svelte";
  import Wallet from "@lucide/svelte/icons/wallet";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import Phone from "@lucide/svelte/icons/phone";
  import Clock from "@lucide/svelte/icons/clock";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Receipt from "@lucide/svelte/icons/receipt";
  import FileLock from "@lucide/svelte/icons/file-lock";
  import UserLock from "@lucide/svelte/icons/user-lock";
  import Scale from "@lucide/svelte/icons/scale";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Send from "@lucide/svelte/icons/send";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    // Ouvrir la caisse ou la fiche de l'élève (identifiants jamais affichés).
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
  } = $props();

  let v = $state<EcranImpayes | null>(null);
  let annee = $state("");
  let texte = $state("");
  let groupe = $state<GroupeImpaye>("tous");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  // Le panneau ouvert sous une ligne : écrire ou déroger.
  let panneau = $state<{ inscription: string; quoi: "ecrire" | "deroger" } | null>(null);
  let contenu = $state("");
  let consequence = $state<Consequence | "">("");
  let motif = $state("");
  let dateFin = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ annee: annee || null, groupe, classe: classe || null, texte: texte.trim() || null, page });

  onMount(async () => {
    await relire();
    document.querySelector<HTMLInputElement>("#chercher-impaye")?.focus();
  });

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranImpayes>("/bureau/impayes", vue());
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }

  function poser(e: EcranImpayes) {
    v = e;
    page = e.page;
    annee = e.annee ?? "";
  }

  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupeImpaye) {
    groupe = g;
    page = 1;
    relire();
  }
  function changerAnnee() {
    classe = "";
    page = 1;
    panneau = null;
    relire();
  }
  function effacer() {
    texte = "";
    groupe = "tous";
    classe = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function ouvrirPanneau(l: LigneImpaye, quoi: "ecrire" | "deroger") {
    panneau = { inscription: l.inscription, quoi };
    refus = "";
    contenu = l.message ?? "";
    consequence = l.a_deroger[0]?.consequence ?? "";
    motif = "";
    dateFin = "";
    await tick();
    document.querySelector<HTMLElement>(quoi === "ecrire" ? "#message-tuteur" : "#motif-derogation")?.focus();
  }

  async function agir(chemin: string, corps: object) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranImpayes>(chemin, { vue: vue(), ...corps }));
      panneau = null;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Wallet size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.annees.length > 1}
      <label class="choix-annee">
        <CalendarRange size={18} />
        <select bind:value={annee} onchange={changerAnnee} aria-label="Année">
          {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
        </select>
      </label>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.sans_regle}<p class="info-impayes"><Info size={18} /> {v.sans_regle}</p>{/if}
    {#if v.arrieres}<p class="info-impayes"><CalendarRange size={18} /> {v.arrieres}</p>{/if}

    <ul class="cartes-filtre cartes-impayes" aria-label="Filtres">
      {#each v.cartes as c, i (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if i === 0}<Wallet size={17} />{:else if i === 1}<Scale size={17} />{:else if i === 2}<FileLock size={17} />{:else if i === 3}<UserLock size={17} />{:else}<ShieldCheck size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !panneau}<Refus message={refus} />{/if}

    <section class={["feuille liste-impayes", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-impaye" bind:value={texte} oninput={chercher} placeholder="Chercher un nom ou un matricule" autocomplete="off" aria-label="Chercher un élève" />
        </label>
        <label class="saisie outil-classe">
          <School size={18} />
          <select bind:value={classe} onchange={() => filtrer(groupe)} aria-label="Classe">
            <option value="">Toutes les classes</option>
            {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
          </select>
        </label>
        {#if v.filtre}
          <button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>
        {/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="impayes" aria-label="Élèves en retard">
          {#each v.lignes as l (l.inscription)}
            <li class="impaye-ligne" data-eleve={l.nom_affiche}>
              <div class="impaye-tete">
                <Avatar nom={l.nom_affiche} />
                <span class="ev-texte">
                  <span class="ev-titre">{l.nom_affiche}</span>
                  <span class="doux">{l.classe}{l.matricule ? ` · ${l.matricule}` : ""}</span>
                  {#if l.contact}<span class="doux impaye-contact"><Phone size={13} /> {l.contact}</span>{/if}
                </span>
                <span class="impaye-montant">
                  <span class="impaye-somme">{l.impaye}</span>
                  {#if l.depuis}<span class="doux"><Clock size={13} /> {l.depuis}</span>{/if}
                  <span class="doux">{l.restant}</span>
                </span>
              </div>
              {#if l.consequences.length || l.derogations.length}
                <div class="impaye-etat">
                  {#each l.consequences as c (c.texte)}<span class={["pastille", c.ton]}>{c.texte}</span>{/each}
                  {#each l.derogations as d (d.derogation)}
                    <span class="impaye-derogation">
                      <ShieldCheck size={15} /> {d.texte}
                      {#if v.peut_deroger}
                        <button class="lien danger" disabled={envoi} onclick={() => agir("/bureau/impayes/retirer", { derogation: d.derogation, version: d.version })}>Retirer</button>
                      {/if}
                    </span>
                  {/each}
                </div>
              {/if}
              <div class="impaye-actions">
                {#if v.peut_encaisser && visibles.includes("argent.encaisser")}
                  <button class="principal" onclick={() => ouvrir("argent.encaisser", l.inscription)}><Wallet size={17} /> Encaisser</button>
                {/if}
                {#if l.ecrire_a}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "ecrire")}><MessageSquare size={17} /> Écrire au tuteur</button>
                {/if}
                {#if l.a_deroger.length}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "deroger")}><ShieldCheck size={17} /> Accorder une dérogation</button>
                {/if}
                {#if visibles.includes("argent.frais_eleve")}
                  <button class="lien" onclick={() => ouvrir("argent.frais_eleve", l.inscription)}><Receipt size={16} /> Frais</button>
                {/if}
                {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                  <button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                {/if}
              </div>

              {#if panneau?.inscription === l.inscription && panneau.quoi === "ecrire"}
                <form class="panneau-impaye" onsubmit={(e) => { e.preventDefault(); agir("/bureau/impayes/ecrire", { inscription: l.ecrire_a, contenu }); }}>
                  <label for="message-tuteur">Message aux tuteurs de {l.nom_affiche}</label>
                  <textarea id="message-tuteur" rows="3" bind:value={contenu}></textarea>
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Annuler</button>
                    <button class="principal" disabled={envoi}><Send size={16} /> Envoyer</button>
                  </div>
                </form>
              {/if}
              {#if panneau?.inscription === l.inscription && panneau.quoi === "deroger"}
                <form class="panneau-impaye" onsubmit={(e) => { e.preventDefault(); agir("/bureau/impayes/deroger", { inscription: l.inscription, consequence, motif, date_fin: dateFin || null }); }}>
                  <label for="consequence-derogation">Dérogation</label>
                  <select id="consequence-derogation" bind:value={consequence}>
                    {#each l.a_deroger as c (c.consequence)}<option value={c.consequence}>{c.libelle}</option>{/each}
                  </select>
                  <label for="motif-derogation">Motif</label>
                  <input id="motif-derogation" bind:value={motif} placeholder="Par exemple : promesse de paiement du père" autocomplete="off" />
                  <label for="fin-derogation">Jusqu'au <span class="doux">facultatif</span></label>
                  <input id="fin-derogation" type="date" bind:value={dateFin} />
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Annuler</button>
                    <button class="principal" disabled={envoi}><ShieldCheck size={16} /> Accorder</button>
                  </div>
                </form>
              {/if}
            </li>
          {/each}
        </ul>
        <footer class="pied-liste">
          <span class="doux">{v.compte}</span>
          {#if v.pages > 1}
            <span class="pages">
              <button class="secondaire" disabled={v.page <= 1} onclick={() => aller(v!.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
              <span>Page {v.page} sur {v.pages}</span>
              <button class="secondaire" disabled={v.page >= v.pages} onclick={() => aller(v!.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
            </span>
          {/if}
        </footer>
      {/if}
    </section>
  {/if}
{/if}
