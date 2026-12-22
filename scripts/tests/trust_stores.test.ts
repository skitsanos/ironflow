import { expect, test } from "bun:test";
import { join } from "node:path";

const root = join(import.meta.dir, "../..");

test("resolved TLS verification and bundled roots include the eMudhra fixes", async () => {
  const lock = Bun.TOML.parse(await Bun.file(join(root, "Cargo.lock")).text()) as {
    package: Array<{ name: string; version: string }>;
  };
  for (const [name, minimum] of [
    ["rustls-webpki", "0.103.16"],
    ["webpki-roots", "1.0.10"],
    ["webpki-root-certs", "1.0.10"],
  ]) {
    const packages = lock.package.filter((entry) => entry.name === name);
    expect(packages.length).toBeGreaterThan(0);
    for (const entry of packages) {
      expect(Bun.semver.satisfies(entry.version, `>=${minimum}`)).toBeTrue();
    }
  }
});

test("both container stages require Debian's patched CA package", async () => {
  const dockerfile = await Bun.file(join(root, "Dockerfile")).text();
  const guard = "dpkg --compare-versions \"$(dpkg-query -W -f='${Version}' ca-certificates)\" ge '20250419~deb12u2'";
  expect(dockerfile.match(/20250419~deb12u2/g)).toHaveLength(2);
  for (const stage of [dockerfile.split(" AS chef\n")[1]?.split("FROM chef")[0], dockerfile.split(" AS runtime\n")[1]]) {
    expect(stage).toContain(guard);
    expect(stage?.indexOf("apt-get install")).toBeLessThan(stage?.indexOf(guard) ?? -1);
  }
});

test("AWS signing enables SigV4a only on the patched SDK and bigint cohort", async () => {
  const manifest = Bun.TOML.parse(await Bun.file(join(root, "Cargo.toml")).text()) as {
    dependencies: Record<string, { version: string; "default-features"?: boolean; features: string[] }>;
  };
  const s3 = manifest.dependencies["aws-sdk-s3"];
  expect(s3["default-features"]).toBeFalse();
  expect(s3.features).toContain("sigv4a");
  expect(Bun.semver.satisfies(s3.version, ">=1.156.0")).toBeTrue();
  expect(Bun.semver.satisfies("1.155.0", s3.version)).toBeFalse();
  expect(s3.features).toContain("default-https-client");
  const lock = Bun.TOML.parse(await Bun.file(join(root, "Cargo.lock")).text()) as {
    package: Array<{ name: string; version: string }>;
  };
  for (const [name, minimum] of [["aws-sdk-s3", "1.156.0"], ["aws-sigv4", "1.6.4"], ["crypto-bigint", "0.7.10"]]) {
    const packages = lock.package.filter((entry) => entry.name === name);
    expect(packages.length).toBeGreaterThan(0);
    for (const entry of packages) {
      expect(Bun.semver.satisfies(entry.version, `>=${minimum}`)).toBeTrue();
    }
  }
});

test("no workflow holds Bun back from the latest release and its embedded trust store", async () => {
  // Bun follows its latest release everywhere. A version input would freeze the
  // embedded roots, which need Bun 1.4.4 or newer (IF-151).
  const steps: Array<{ uses?: string; with?: Record<string, unknown> }> = [];
  for (const file of new Bun.Glob(".github/workflows/*.yml").scanSync({ cwd: root, dot: true })) {
    const { jobs } = Bun.YAML.parse(await Bun.file(join(root, file)).text()) as {
      jobs: Record<string, { steps?: typeof steps }>;
    };
    for (const job of Object.values(jobs)) steps.push(...(job.steps ?? []));
  }
  const installers = steps.filter((step) => step.uses?.startsWith("oven-sh/setup-bun@"));
  expect(installers.length).toBeGreaterThan(0);
  for (const installer of installers) {
    expect(Object.keys(installer.with ?? {}).filter((key) => key.startsWith("bun-version"))).toEqual([]);
  }
});
