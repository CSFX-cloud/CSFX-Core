<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import type { UpdateStatus } from "$lib/api/system";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import { fleetNodes, sampleRollout } from "$lib/story-mocks/settings-fixtures";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import UpdatesPage from "./+page.svelte";

	const BASE_STATUS: UpdateStatus = { current_version: "0.42.0", desired_version: null, build_status: null, last_result: "success", paused: false, rollout: null };

	const { Story } = defineMeta({
		title: "Pages/Ops/Updates",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/update") },
	});

	const withStatus = (status: Partial<UpdateStatus>) => () => mockApi({ ...storyApiRoutes, "/agents": fleetNodes, "/system/update/status": { ...BASE_STATUS, ...status } });
</script>

<Story name="Default" beforeEach={withStatus({})}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Update scheduled" beforeEach={withStatus({ desired_version: "0.43.0", build_status: "building" })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Paused" beforeEach={withStatus({ paused: true })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Failed update" beforeEach={withStatus({ last_result: "failed" })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Rolling out" beforeEach={withStatus({ desired_version: "0.43.0", rollout: sampleRollout("running", 1, 2) })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Rollout halted" beforeEach={withStatus({ desired_version: "0.43.0", last_result: "failed", rollout: sampleRollout("halted", 1, 2) })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Rollout complete" beforeEach={withStatus({ rollout: sampleRollout("complete", 1, 12) })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Rollout paused" beforeEach={withStatus({ desired_version: "0.43.0", paused: true, rollout: sampleRollout("running", 1, 2) })}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Confirm rollback" beforeEach={withStatus({ desired_version: "0.43.0", rollout: sampleRollout("running", 1, 2) })} play={clickElements(".cx-section__head .nd-danger")}>
	<AppLayout><SettingsLayout><UpdatesPage /></SettingsLayout></AppLayout>
</Story>
