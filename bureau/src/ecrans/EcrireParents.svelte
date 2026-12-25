<script lang="ts">
  // « Écrire aux parents » (B14, D-072) : à qui (D128), le texte ou un modèle, les champs que
  // ce public sait remplir, les canaux qui préviennent (D130), l'aperçu du moteur (D-038), puis
  // l'envoi ; ses derniers messages, qu'on peut annuler. L'écran ne calcule rien.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranEcrire, PublicMessage, CanalExterne, ApercuMessage, EleveTrouveMessage } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import MessageSquarePlus from "@lucide/svelte/icons/message-square-plus";
  import Users from "@lucide/svelte/icons/users";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import Layers from "@lucide/svelte/icons/layers";
  import FileText from "@lucide/svelte/icons/file-text";
  import Type from "@lucide/svelte/icons/type";
  import Eye from "@lucide/svelte/icons/eye";
  import Send from "@lucide/svelte/icons/send";
  import Info from "@lucide/svelte/icons/info";
  import Inbox from "@lucide/svelte/icons/inbox";
  import History from "@lucide/svelte/icons/history";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import X from "@lucide/svelte/icons/x";
  import Plus from "@lucide/svelte/icons/plus";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranEcrire | null>(null);
  let publicChoisi = $state<PublicMessage>("classe");
  let classe = $state("");
  let niveau = $state("");
  let cycle = $state("");
  let eleve = $state<EleveTrouveMessage | null>(null);
  let texteEleve = $state("");
  let trouves = $state<EleveTrouveMessage[]>([]);
  let objet = $state("");
  let contenu = $state("");
  let modele = $state("");
  let canaux = $state<CanalExterne[]>([]);
  let principaux = $state(false);
  let apercu = $state<ApercuMessage | null>(null);
  let refus = $state("");
  let envoi = $state(false);
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const choix = $derived(v?.publics.find((p) => p.public === publicChoisi) ?? null);
  const familles = $derived(publicChoisi !== "enseignants" && publicChoisi !== "personnel");

  onMount(async () => {
    const e = await lire<EcranEcrire>("/bureau/ecrire_parents");
    if (e) poser(e, true);
  });

  function poser(e: EcranEcrire, debut = false) {
    v = e;
    if (debut) {
      canaux = e.canaux.map((c) => c.canal);
      if (!e.publics.some((p) => p.public === publicChoisi)) publicChoisi = e.publics[0]?.public ?? "classe";
      classe = e.classes[0]?.classe ?? "";
      niveau = e.niveaux[0]?.id ?? "";
      cycle = e.cycles[0]?.id ?? "";
    }
  }

  function changer() {
    apercu = null;
    refus = "";
  }
  function choisirPublic(p: PublicMessage) {
    publicChoisi = p;
    changer();
  }
  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(async () => {
      trouves = texteEleve.trim().length >= 2 ? ((await lire<EleveTrouveMessage[]>("/bureau/ecrire_parents/chercher", { texte: texteEleve })) ?? []) : [];
    }, 200);
  }
  function prendreModele() {
    const m = v?.modeles.find((x) => x.nom === modele);
    if (m) {
      contenu = m.contenu;
      objet = m.objet ?? "";
    }
    changer();
  }
  function inserer(code: string) {
    const zone = document.querySelector<HTMLTextAreaElement>("#texte-message");
    const debut = zone?.selectionStart ?? contenu.length;
    const fin = zone?.selectionEnd ?? contenu.length;
    contenu = contenu.slice(0, debut) + code + contenu.slice(fin);
    changer();
    requestAnimationFrame(() => {
      zone?.focus();
      zone?.setSelectionRange(debut + code.length, debut + code.length);
    });
  }
  function basculer(c: CanalExterne) {
    canaux = canaux.includes(c) ? canaux.filter((x) => x !== c) : [...canaux, c];
    changer();
  }

  const message = () => ({
    public: publicChoisi,
    inscription: publicChoisi === "tuteurs_eleve" ? (eleve?.inscription ?? null) : null,
    classe: publicChoisi === "classe" ? classe || null : null,
    niveau: publicChoisi === "niveau" ? niveau || null : null,
    cycle: publicChoisi === "cycle" ? cycle || null : null,
    objet: objet.trim() || null,
    contenu,
    canaux: familles ? canaux : [],
    contact_principal_seulement: familles && principaux,
  });

  async function voir() {
    envoi = true;
    refus = "";
    try {
      apercu = await moteur.appeler<ApercuMessage>("/bureau/ecrire_parents/apercu", { message: message() });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function agir(chemin: string, corps: object, vider: boolean) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranEcrire>(chemin, corps));
      if (vider) {
        contenu = "";
        objet = "";
        modele = "";
        apercu = null;
      }
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

{#if v}
  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.fait}<p class="bandeau-fait"><CircleCheck size={18} /> {v.fait}</p>{/if}
    <div class="ecrire-grille">
      <form class="formulaire ecrire-form" onsubmit={(e) => { e.preventDefault(); agir("/bureau/ecrire_parents/envoyer", { message: message() }, true); }}>
        <header class="entete">
          <span class="pastille-icone"><MessageSquarePlus size={24} /></span>
          <div>
            <h1>{v.titre}</h1>
            <p>{v.aide}</p>
          </div>
        </header>
        <div class="corps">
          <div class="champ">
            <span class="etiquette">À qui</span>
            <div class="ecrire-publics" role="radiogroup" aria-label="À qui">
              {#each v.publics as p (p.public)}
                <button type="button" role="radio" aria-checked={p.public === publicChoisi} class={["ecrire-public", p.public === publicChoisi && "actif"]} onclick={() => choisirPublic(p.public)}>{p.libelle}</button>
              {/each}
            </div>
            {#if choix}<span class="aide-champ">{choix.aide}</span>{/if}
          </div>

          {#if publicChoisi === "tuteurs_eleve"}
            <div class="champ ecrire-recherche">
              <span class="etiquette">L'élève</span>
              {#if eleve}
                <div class="ecrire-eleve"><Users size={18} /> <span>{eleve.libelle}</span>
                  <button type="button" class="lien" aria-label="Changer d'élève" onclick={() => { eleve = null; changer(); }}><X size={17} /></button>
                </div>
              {:else}
                <span class="saisie"><Search size={18} /><input id="eleve-message" bind:value={texteEleve} oninput={chercher} placeholder="Nom ou matricule" autocomplete="off" /></span>
                {#if trouves.length}
                  <ul class="ecrire-trouves">
                    {#each trouves as t (t.inscription)}
                      <li><button type="button" onclick={() => { eleve = t; trouves = []; texteEleve = ""; changer(); }}>{t.libelle}</button></li>
                    {/each}
                  </ul>
                {/if}
              {/if}
            </div>
          {:else if publicChoisi === "classe"}
            <label class="champ">
              <span class="etiquette">La classe</span>
              <span class="saisie"><School size={18} />
                <select id="classe-message" bind:value={classe} onchange={changer}>
                  {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
                </select>
              </span>
            </label>
          {:else if publicChoisi === "niveau"}
            <label class="champ">
              <span class="etiquette">Le niveau</span>
              <span class="saisie"><Layers size={18} />
                <select bind:value={niveau} onchange={changer}>
                  {#each v.niveaux as n (n.id)}<option value={n.id}>{n.libelle}</option>{/each}
                </select>
              </span>
            </label>
          {:else if publicChoisi === "cycle"}
            <label class="champ">
              <span class="etiquette">Le cycle</span>
              <span class="saisie"><Layers size={18} />
                <select bind:value={cycle} onchange={changer}>
                  {#each v.cycles as c (c.id)}<option value={c.id}>{c.libelle}</option>{/each}
                </select>
              </span>
            </label>
          {/if}

          {#if v.modeles.length}
            <label class="champ">
              <span class="etiquette">Partir d'un modèle <span class="facultatif">facultatif</span></span>
              <span class="saisie"><FileText size={18} />
                <select id="modele-message" bind:value={modele} onchange={prendreModele}>
                  <option value="">Aucun : écrire librement</option>
                  {#each v.modeles as m (m.nom)}<option value={m.nom}>{m.nom}</option>{/each}
                </select>
              </span>
            </label>
          {/if}
          <label class="champ">
            <span class="etiquette">Objet <span class="facultatif">facultatif</span></span>
            <span class="saisie"><Type size={18} /><input id="objet-message" bind:value={objet} oninput={changer} placeholder="Par exemple : Réunion des parents" autocomplete="off" /></span>
          </label>
          <div class="champ">
            <label class="etiquette" for="texte-message">Message</label>
            <textarea id="texte-message" class="ecrire-texte" rows="5" bind:value={contenu} oninput={changer} placeholder="Bonjour, …"></textarea>
            {#if choix?.champs.length}
              <div class="ecrire-champs">
                <span class="aide-champ">Insérer :</span>
                {#each choix.champs as c (c.code)}
                  <button type="button" class="ecrire-champ" onclick={() => inserer(c.code)}><Plus size={13} /> {c.libelle}</button>
                {/each}
              </div>
            {/if}
          </div>

          {#if familles}
            <div class="champ">
              <span class="etiquette">Prévenir aussi par</span>
              {#if v.canaux.length}
                <div class="ecrire-canaux">
                  <span class="ecrire-canal fixe"><Inbox size={16} /> Boîte de réception</span>
                  {#each v.canaux as c (c.canal)}
                    <label class="ecrire-canal"><input type="checkbox" checked={canaux.includes(c.canal)} onchange={() => basculer(c.canal)} /> {c.libelle}</label>
                  {/each}
                </div>
              {:else}
                <span class="aide-champ ecrire-sans-canal"><Inbox size={15} /> {v.sans_canal}</span>
              {/if}
              <label class="ecrire-canal"><input type="checkbox" bind:checked={principaux} onchange={changer} /> Seulement le contact principal de chaque élève</label>
            </div>
          {/if}

          {#if refus}<Refus message={refus} />{/if}
          <div class="ecrire-boutons">
            <button type="button" class="secondaire" disabled={envoi || !contenu.trim()} onclick={voir}><Eye size={17} /> Voir l'aperçu</button>
            <button class="principal" disabled={envoi || !contenu.trim()}><Send size={17} /> Envoyer</button>
          </div>
        </div>
      </form>

      <div class="ecrire-cote">
        {#if apercu}
          <section class="ecrire-apercu" aria-label="Aperçu">
            <h2><Eye size={18} /> Aperçu</h2>
            {#if apercu.objet}<p class="ecrire-objet">{apercu.objet}</p>{/if}
            <p class="ecrire-bulle">{apercu.contenu}</p>
            <ul>
              {#each apercu.lignes as l, i (i)}<li>{l}</li>{/each}
            </ul>
          </section>
        {/if}
        <section class="ecrire-derniers">
          <h2><History size={18} /> Mes derniers messages</h2>
          {#if v.derniers.length}
            <ul>
              {#each v.derniers as d (d.message)}
                <li class={[d.annule && "annule"]}>
                  <span class="ev-texte">
                    <span class="ev-titre">{d.titre}</span>
                    <span class="doux">{d.detail}</span>
                  </span>
                  {#if !d.annule}
                    <button class="lien" disabled={envoi} onclick={() => agir("/bureau/ecrire_parents/annuler", { message: d.message, version: d.version }, false)}><Undo2 size={15} /> Annuler</button>
                  {/if}
                </li>
              {/each}
            </ul>
          {:else}
            <p class="doux">Aucun message écrit cette année.</p>
          {/if}
        </section>
      </div>
    </div>
  {/if}
{/if}
