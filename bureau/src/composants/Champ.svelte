<script lang="ts">
  // Un champ : étiquette au-dessus, icône dans le champ, aide en petit dessous.
  import type { Component } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";

  let {
    etiquette,
    icone: Icone,
    aide = "",
    value = $bindable(""),
    ...attributs
  }: {
    etiquette: string;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    icone: Component<any>;
    aide?: string;
    value?: string;
  } & Omit<HTMLInputAttributes, "value"> = $props();

  // Un mot de passe se relit d'un geste (D-104) : moins de refus pour une lettre de travers.
  const secret = $derived(attributs.type === "password");
  let montre = $state(false);
  const id = $props.id();
</script>

<div class="champ">
  <label class="etiquette" for={id}>{etiquette}</label>
  <span class="saisie">
    <Icone size={18} />
    <input {id} bind:value {...attributs} type={secret && montre ? "text" : attributs.type} aria-describedby={aide ? `${id}-aide` : undefined} />
    {#if secret}
      <button type="button" class="oeil" aria-pressed={montre} aria-label="Voir ce qui est écrit" onclick={() => (montre = !montre)}>
        {#if montre}<EyeOff size={18} />{:else}<Eye size={18} />{/if}
      </button>
    {/if}
  </span>
  {#if aide}<span class="aide-champ" id="{id}-aide">{aide}</span>{/if}
</div>
