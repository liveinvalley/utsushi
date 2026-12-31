// Test stack for the keyboard tests before P4: utsushi on Windows Server 2025,
// and Guacamole from the fixed commits of ADR-020 on a Linux instance. Nothing
// listens to the internet; the browser reaches Guacamole through a port
// forwarded by Systems Manager. Delete the stack after the tests.
import * as cdk from "aws-cdk-lib";
import * as ec2 from "aws-cdk-lib/aws-ec2";
import * as iam from "aws-cdk-lib/aws-iam";
import * as s3 from "aws-cdk-lib/aws-s3";
import * as secrets from "aws-cdk-lib/aws-secretsmanager";

const app = new cdk.App();
const stack = new cdk.Stack(app, "UtsushiInputTest", {
  description: "utsushi: keyboard tests before P4 (temporary)",
});

// Public subnet without inbound rules from outside: no NAT gateway needed.
const vpc = new ec2.Vpc(stack, "Vpc", {
  maxAzs: 1,
  natGateways: 0,
  subnetConfiguration: [{ name: "public", subnetType: ec2.SubnetType.PUBLIC }],
});

const bucket = new s3.Bucket(stack, "Files", {
  blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL,
  enforceSSL: true,
  removalPolicy: cdk.RemovalPolicy.DESTROY,
  autoDeleteObjects: true,
});

const role = new iam.Role(stack, "InstanceRole", {
  assumedBy: new iam.ServicePrincipal("ec2.amazonaws.com"),
  managedPolicies: [iam.ManagedPolicy.fromAwsManagedPolicyName("AmazonSSMManagedInstanceCore")],
});
bucket.grantRead(role);
// For the log of utsushi, which is too long for the output of a command.
bucket.grantPut(role, "logs/*");

function secret(id: string, description: string, length: number, exclude?: string) {
  const s = new secrets.Secret(stack, id, {
    description,
    generateSecretString: {
      passwordLength: length,
      excludePunctuation: exclude === undefined,
      excludeCharacters: exclude ?? "0O1lI",
    },
    removalPolicy: cdk.RemovalPolicy.DESTROY,
  });
  s.grantRead(role);
  return s;
}

// Typed by hand. The symbols left are @ : + * = & ( ), which sit on different
// keys of a JIS and a US keyboard.
const windowsPassword = secret(
  "WindowsPassword",
  "utsushi input test: the Windows user tester",
  12,
  "0O1lI!\"#$%',-./;<>?[\\]^_`{|}~",
);
const vncPassword = secret("VncPassword", "utsushi input test: VNC", 8);
// For the second Windows user, who signs in over RDP only.
const rdpPassword = secret("RdpPassword", "utsushi input test: the Windows user rdptester", 20);
// An administrator, for the UAC prompt of check 9. Typed by hand, like the first.
const adminPassword = secret(
  "AdminPassword",
  "utsushi input test: the Windows user admintester",
  12,
  "0O1lI!\"#$%',-./;<>?[\\]^_`{|}~",
);
const guacPassword = secret("GuacPassword", "utsushi input test: Guacamole user owner", 12);

const linuxGroup = new ec2.SecurityGroup(stack, "LinuxGroup", { vpc });
const windowsGroup = new ec2.SecurityGroup(stack, "WindowsGroup", { vpc });
windowsGroup.addIngressRule(linuxGroup, ec2.Port.tcpRange(5900, 5903), "VNC from the Linux instance");
windowsGroup.addIngressRule(linuxGroup, ec2.Port.tcp(3389), "RDP from FreeRDP");

const windows = new ec2.Instance(stack, "Windows", {
  vpc,
  role,
  securityGroup: windowsGroup,
  associatePublicIpAddress: true,
  // "run.sh deploy gpu" gives one with a graphics card.
  instanceType: new ec2.InstanceType(app.node.tryGetContext("windowsType") ?? "t3.medium"),
  machineImage: ec2.MachineImage.fromSsmParameter(
    "/aws/service/ami-windows-latest/Windows_Server-2025-English-Full-Base",
    { os: ec2.OperatingSystemType.WINDOWS },
  ),
  requireImdsv2: true,
});

const linux = new ec2.Instance(stack, "Linux", {
  vpc,
  role,
  securityGroup: linuxGroup,
  associatePublicIpAddress: true,
  instanceType: ec2.InstanceType.of(ec2.InstanceClass.T3, ec2.InstanceSize.LARGE),
  machineImage: ec2.MachineImage.fromSsmParameter(
    "/aws/service/canonical/ubuntu/server/24.04/stable/current/amd64/hvm/ebs-gp3/ami-id",
    { os: ec2.OperatingSystemType.LINUX },
  ),
  blockDevices: [{ deviceName: "/dev/sda1", volume: ec2.BlockDeviceVolume.ebs(40, { encrypted: true }) }],
  requireImdsv2: true,
});

const outputs: Record<string, string> = {
  BucketName: bucket.bucketName,
  WindowsInstanceId: windows.instanceId,
  WindowsPrivateIp: windows.instancePrivateIp,
  LinuxInstanceId: linux.instanceId,
  WindowsSecret: windowsPassword.secretArn,
  VncSecret: vncPassword.secretArn,
  GuacSecret: guacPassword.secretArn,
  RdpSecret: rdpPassword.secretArn,
  AdminSecret: adminPassword.secretArn,
};
for (const [name, value] of Object.entries(outputs)) {
  new cdk.CfnOutput(stack, name, { value });
}
