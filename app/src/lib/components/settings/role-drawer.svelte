<script lang="ts">
    import { createRole, updateRole, type Permission, type Role } from "$lib/api/roles";
    import type { ResourceGroup } from "$lib/api/resource-groups";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";

    type Props = { permissions: Permission[]; resourceGroups: ResourceGroup[]; onSaved: () => Promise<void> };

    let { permissions, resourceGroups, onSaved }: Props = $props();

    let visible = $state(false);
    let editing = $state<Role | null>(null);
    let name = $state("");
    let description = $state("");
    let selected = $state<Set<string>>(new Set());
    let restricted = $state(false);
    let allowedGroups = $state<Set<string>>(new Set());
    let saving = $state(false);
    let error = $state<string | null>(null);

    const readOnly = $derived(editing?.is_system_role ?? false);
    const permissionsByResource = $derived(
        Object.entries(Object.groupBy(permissions, (permission) => permission.resource)) as [string, Permission[]][],
    );

    export function open(role: Role | null) {
        editing = role;
        name = role?.name ?? "";
        description = role?.description ?? "";
        selected = new Set(role?.permission_ids ?? []);
        restricted = role?.restrict_resource_groups ?? false;
        allowedGroups = new Set(role?.resource_group_ids ?? []);
        error = null;
        visible = true;
    }

    function close() {
        visible = false;
        error = null;
    }

    function toggle(current: Set<string>, id: string): Set<string> {
        const next = new Set(current);
        if (!next.delete(id)) next.add(id);
        return next;
    }

    async function save() {
        if (name.trim() === "") return;
        saving = true;
        error = null;
        const input = {
            name: name.trim(),
            description: description.trim() === "" ? null : description.trim(),
            permission_ids: [...selected],
            restrict_resource_groups: restricted,
            resource_group_ids: restricted ? [...allowedGroups] : [],
        };
        try {
            if (editing) {
                await updateRole(editing.id, input);
            } else {
                await createRole(input);
            }
            close();
            await onSaved();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to save role";
        } finally {
            saving = false;
        }
    }
</script>

<SideDrawer open={visible} title={editing ? (readOnly ? "Role permissions" : "Edit role") : "Create role"} subtitle={editing?.name} wide onclose={close}>
    {#snippet footer()}
        {#if error}<p class="cx-hint cx-hint--error" style="margin-right: auto">{error}</p>{/if}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={close}>{readOnly ? "Close" : "Cancel"}</button>
        {#if !readOnly}
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="role-form" disabled={saving || name.trim() === ""} aria-busy={saving}>
                {saving ? "Saving" : "Save"}
            </button>
        {/if}
    {/snippet}

    <form
        id="role-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            save();
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="role-name">Name</label>
            <input class="cx-input" id="role-name" bind:value={name} disabled={readOnly} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="role-description">Description</label>
            <input class="cx-input" id="role-description" bind:value={description} disabled={readOnly} />
        </div>

        <section class="st-note" style="display: grid; gap: 12px" aria-labelledby="role-groups">
            <div>
                <h3 class="cx-panel__title" id="role-groups">Resource groups</h3>
                <p class="cx-hint">Choose which resource groups this role can see and use. Its permissions only apply inside them.</p>
            </div>
            <div class="cx-tabs cx-tabs--contained cx-tabs--sm" role="tablist" aria-label="Resource group access">
                <button class="cx-tab" role="tab" type="button" aria-selected={!restricted} disabled={readOnly} onclick={() => (restricted = false)}>All groups</button>
                <button class="cx-tab" role="tab" type="button" aria-selected={restricted} disabled={readOnly} onclick={() => (restricted = true)}>Selected groups</button>
            </div>
            {#if restricted}
                {#if resourceGroups.length === 0}
                    <p class="cx-hint">There are no resource groups yet. A role limited to none sees no resource groups.</p>
                {/if}
                <div style="display: grid; gap: 8px">
                    {#each resourceGroups as group (group.id)}
                        <label class="cx-check" style="font-size: 13px">
                            <input type="checkbox" checked={allowedGroups.has(group.id)} onchange={() => (allowedGroups = toggle(allowedGroups, group.id))} />
                            {group.name}
                        </label>
                    {/each}
                </div>
            {/if}
        </section>

        <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 12px">
            {#each permissionsByResource as [resource, items] (resource)}
                <div class="st-note" style="display: grid; gap: 8px; align-content: start">
                    <h3 class="cx-panel__title">{resource}</h3>
                    {#each items as permission (permission.id)}
                        <label class="cx-check" title={permission.description ?? ""} style="font-size: 13px">
                            <input type="checkbox" checked={selected.has(permission.id)} onchange={() => (selected = toggle(selected, permission.id))} disabled={readOnly} />
                            {permission.action}
                        </label>
                    {/each}
                </div>
            {/each}
        </div>
    </form>
</SideDrawer>
