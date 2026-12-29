<script lang="ts">
  // « Frais d'un élève » (B12, D-070) : chercher l'élève (ou venir de sa fiche, des impayés),
  // puis ses frais sur toute l'année (D63) — réductions (D64), échéancier (D62), ajout et
  // annulation ; la fratrie est proposée, jamais appliquée ; les frais manquants se rattrapent.
  // Le moteur rédige tout ; l'écran ne calcule rien.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EleveAFrais, FraisEleve, FraisLigne } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Jauge from "../composants/Jauge.svelte";
  import Search from "@lucide/svelte/icons/search";
  import Receipt from "@lucide/svelte/icons/receipt";
  import Wallet from "@lucide/svelte/icons/wallet";
  import Percent from "@lucide/svelte/icons/percent";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import Ban from "@lucide/svelte/icons/ban";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Info from "@lucide/svelte/icons/info";
  import Users from "@lucide/svelte/icons/users";
  import X from "@lucide/svelte/icons/x";
  import Check from "@lucide/svelte/icons/check";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
    pour,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string) => void;
    visibles: string[];
    // Ouvert depuis la fiche ou les impayés : l'inscription de l'élève (jamais affichée).
    pour?: string;
  } = $props();

  let v = $state<FraisEleve | null>(null);
  let texte = $state("");
  let trouves = $state<EleveAFrais[] | null>(null);
  let refus = $state("");
  let envoi = $state(false);
  // Le panneau ouvert sous un frais.
  let panneau = $state<{ frais: string; quoi: "reduire" | "echeancier" | "annuler" | "retirer"; reduction?: string; version?: number } | null>(null);
  let motif = $state("");
  let typeReduction = $state("");
  let valeur = $state("");
  let lignes = $state<{ libelle: string; date_limite: string; montant: string }[]>([]);
  let ajout = $state("");
  let montantAjout = $state("");
  let recherche = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  onMount(async () => {
    v = await lire<FraisEleve>("/bureau/frais_eleve", { inscription: pour ?? null });
    if (!pour) document.querySelector<HTMLInputElement>("#chercher-frais")?.focus();
  });

  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(async () => {
      const n = ++recherche;
      const t = texte.trim() ? await lire<EleveAFrais[]>("/bureau/frais_eleve/chercher", { texte }) : [];
      if (n === recherche) trouves = t;
    }, 200);
  }

  async function choisir(e: EleveAFrais) {
    trouves = null;
    texte = "";
    panneau = null;
    refus = "";
    v = await lire<FraisEleve>("/bureau/frais_eleve", { inscription: e.inscription });
  }

  async function ouvrirPanneau(f: FraisLigne, quoi: "reduire" | "echeancier" | "annuler") {
    panneau = { frais: f.frais, quoi };
    refus = "";
    motif = "";
    typeReduction = v?.types_reduction[0]?.code ?? "";
    valeur = "";
    lignes = f.echeances.map((x) => ({ libelle: x.libelle, date_limite: x.date_limite, montant: String(x.valeur) }));
    if (!lignes.length) lignes = [{ libelle: "", date_limite: "", montant: "" }];
    await tick();
    document.querySelector<HTMLElement>(".panneau-frais input, .panneau-frais select")?.focus();
  }

  async function agir(chemin: string, corps: object) {
    if (!v?.inscription && chemin !== "/bureau/frais_eleve/rattraper") return;
    envoi = true;
    refus = "";
    try {
      v = await moteur.appeler<FraisEleve>(chemin, { inscription: v?.inscription ?? null, ...corps });
      panneau = null;
      ajout = "";
      montantAjout = "";
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  const unite = $derived(v?.types_reduction.find((t) => t.code === typeReduction)?.unite ?? "");
  const nombreOuNul = (x: string) => (x.trim() ? Number(x.replace(/\s/g, "")) : null);
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Receipt size={17} /><span>{v.detail ?? "Ajouter un frais, accorder une réduction, ajuster un échéancier."}</span></p>
    </div>
    {#if v.inscription && v.peut_encaisser && visibles.includes("argent.encaisser")}
      <button class="principal bandeau-bouton" onclick={() => ouvrir("argent.encaisser", v!.inscription!)}><Wallet size={18} /> Encaisser</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.manquants}
      <div class="info-frais">
        <Info size={18} />
        <span>{v.manquants}</span>
        <button class="secondaire" disabled={envoi} onclick={() => agir("/bureau/frais_eleve/rattraper", {})}><WandSparkles size={16} /> Créer les frais manquants</button>
      </div>
    {/if}

    <div class="recherche-frais">
      <label class="saisie outil-recherche">
        <Search size={18} />
        <input id="chercher-frais" bind:value={texte} oninput={chercher} placeholder={v.inscription ? "Un autre élève : nom ou matricule" : "Chercher un élève : nom ou matricule"} autocomplete="off" aria-label="Chercher un élève" />
      </label>
      {#if trouves && texte.trim()}
        <ul class="trouves-frais">
          {#each trouves as e (e.inscription)}
            <li><button onclick={() => choisir(e)}><span class="ev-titre">{e.nom_affiche}</span><span class="doux">{e.detail}</span></button></li>
          {:else}
            <li class="doux">Aucun élève trouvé.</li>
          {/each}
        </ul>
      {/if}
    </div>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !panneau}<Refus message={refus} />{/if}

    {#if v.inscription}
      {#if v.fratrie}<p class="info-frais"><Users size={18} /> <span>{v.fratrie}</span></p>{/if}
      <ul class="cartes-caisse" aria-label="Le compte">
        {#each v.cartes as k (k.titre)}
          <li class={["carte-caisse", k.ton]}>
            <span class="carte-caisse-tete">{k.titre}</span>
            <span class="carte-caisse-valeur">{k.valeur}</span>
            <span class="carte-caisse-detail">{k.detail}</span>
          </li>
        {/each}
      </ul>
    {/if}

    {#if v.vide}
      <div class="vide"><Receipt size={34} /><p>{v.vide}</p></div>
    {/if}

    <div class="frais-liste">
      {#each v.frais as f (f.frais)}
        <article class={["formulaire frais-carte", f.annule && "frais-annule"]} aria-label={`Frais ${f.libelle}`}>
          <header class="entete">
            <span class="pastille-icone"><Receipt size={22} /></span>
            <div>
              <h1>{f.libelle} · {f.montant}</h1>
              <p>{f.resume}</p>
              {#if f.paye}<Jauge jauge={f.paye} />{/if}
            </div>
          </header>
          <div class="corps">
            {#if f.annule}<p class="frais-motif">{f.annule}</p>{/if}
            {#each f.reductions as r (r.reduction)}
              <p class={["frais-reduction", r.annulee && "retiree"]}>
                <Percent size={15} />
                <span>{r.texte}{#if r.annulee}<span class="doux"> · {r.annulee}</span>{/if}</span>
                {#if !r.annulee && v.peut_reduire && !f.annule}
                  <button class="lien danger" onclick={() => { panneau = { frais: f.frais, quoi: "retirer", reduction: r.reduction, version: r.version }; motif = ""; refus = ""; }}>Retirer</button>
                {/if}
              </p>
            {/each}
            {#if f.sans_echeancier}<p class="doux">{f.sans_echeancier}</p>{/if}
            {#if f.echeances.length}
              <ol class="echeances-frais">
                {#each f.echeances as x (x.date_limite)}
                  <li>
                    <span>{x.libelle}</span>
                    <span class="doux">{x.date}</span>
                    <span class="echeance-montant">{x.montant}</span>
                    <span class={["pastille", x.ton]}>{x.etat}</span>
                  </li>
                {/each}
              </ol>
            {/if}
            {#if f.annulation_impossible}<p class="doux">{f.annulation_impossible}</p>{/if}

            {#if panneau?.frais === f.frais}
              {#if panneau.quoi === "reduire"}
                <form class="panneau-frais" onsubmit={(e) => { e.preventDefault(); agir("/bureau/frais_eleve/reduire", { frais: f.frais, version: f.version, type_reduction: typeReduction, valeur: nombreOuNul(valeur), motif }); }}>
                  <label for="type-reduction">Réduction</label>
                  <select id="type-reduction" bind:value={typeReduction}>
                    {#each v.types_reduction as t (t.code)}<option value={t.code}>{t.libelle}</option>{/each}
                  </select>
                  <label for="valeur-reduction">Valeur <span class="doux">facultative : sinon celle du type</span></label>
                  <span class="saisie"><input id="valeur-reduction" inputmode="numeric" bind:value={valeur} autocomplete="off" /><span class="unite">{unite}</span></span>
                  <label for="motif-frais">Motif</label>
                  <input id="motif-frais" bind:value={motif} placeholder="Par exemple : deux enfants dans l'école" autocomplete="off" />
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Annuler</button>
                    <button class="principal" disabled={envoi}><Check size={16} /> Accorder</button>
                  </div>
                </form>
              {:else if panneau.quoi === "echeancier"}
                <form class="panneau-frais" onsubmit={(e) => { e.preventDefault(); agir("/bureau/frais_eleve/echeancier", { frais: f.frais, version: f.version, echeances: lignes.map((l) => ({ libelle: l.libelle, date_limite: l.date_limite, montant: Number(l.montant.replace(/\s/g, "")) })) }); }}>
                  <p class="doux">{f.cible}</p>
                  {#each lignes as l, k (k)}
                    <div class="ligne-echeance">
                      <input bind:value={l.libelle} placeholder="Libellé" aria-label="Libellé de l'échéance" />
                      <input type="date" bind:value={l.date_limite} aria-label="Date limite" />
                      <input inputmode="numeric" bind:value={l.montant} placeholder="Montant" aria-label="Montant en GNF" />
                      <button type="button" class="lien" aria-label="Retirer cette échéance" onclick={() => (lignes = lignes.filter((_, j) => j !== k))}><Trash2 size={16} /></button>
                    </div>
                  {/each}
                  <button type="button" class="lien" onclick={() => (lignes = [...lignes, { libelle: "", date_limite: "", montant: "" }])}><Plus size={16} /> Ajouter une échéance</button>
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Annuler</button>
                    <button class="principal" disabled={envoi}><Check size={16} /> Enregistrer l'échéancier</button>
                  </div>
                </form>
              {:else}
                <form class="panneau-frais" onsubmit={(e) => { e.preventDefault(); if (panneau?.quoi === "retirer") agir("/bureau/frais_eleve/retirer_reduction", { reduction: panneau.reduction, version: panneau.version, motif }); else agir("/bureau/frais_eleve/annuler", { frais: f.frais, version: f.version, motif }); }}>
                  <label for="motif-frais">{panneau.quoi === "retirer" ? "Pourquoi retirer cette réduction ?" : "Pourquoi annuler ce frais ?"}</label>
                  <input id="motif-frais" bind:value={motif} autocomplete="off" />
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Garder</button>
                    <button class="principal danger" disabled={envoi}><Ban size={16} /> {panneau.quoi === "retirer" ? "Retirer la réduction" : "Annuler le frais"}</button>
                  </div>
                </form>
              {/if}
            {:else if !f.annule}
              <div class="actions-frais">
                {#if f.peut_reduire && v.types_reduction.length}
                  <button class="secondaire" onclick={() => ouvrirPanneau(f, "reduire")}><Percent size={16} /> Accorder une réduction</button>
                {/if}
                {#if f.peut_echeancier}
                  <button class="secondaire" onclick={() => ouvrirPanneau(f, "echeancier")}><CalendarRange size={16} /> Ajuster l'échéancier</button>
                {/if}
                {#if f.peut_annuler}
                  <button class="lien danger" onclick={() => ouvrirPanneau(f, "annuler")}><Ban size={16} /> Annuler ce frais</button>
                {/if}
              </div>
            {/if}
          </div>
        </article>
      {/each}
    </div>

    {#if v.inscription && v.peut_gerer && v.a_ajouter.length}
      <form class="ajout-frais" aria-label="Ajouter un frais" onsubmit={(e) => { e.preventDefault(); agir("/bureau/frais_eleve/ajouter", { type_frais: ajout, montant: nombreOuNul(montantAjout) }); }}>
        <h2><Plus size={18} /> Ajouter un frais</h2>
        <select bind:value={ajout} aria-label="Frais à ajouter">
          <option value="">Choisir un frais</option>
          {#each v.a_ajouter as a (a.code)}<option value={a.code}>{a.libelle}</option>{/each}
        </select>
        <span class="saisie"><input inputmode="numeric" bind:value={montantAjout} placeholder="Montant : celui du tarif" aria-label="Montant (facultatif)" /><span class="unite">GNF</span></span>
        <button class="principal" disabled={!ajout || envoi}><Plus size={16} /> Ajouter</button>
      </form>
    {/if}
  {/if}
{/if}
