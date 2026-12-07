// Test stack for platform C of the P0 hardware tests: one Windows Server 2025
// instance that runs the probe, and one Linux instance that opens an RDP
// session to it with FreeRDP. Both are reached through Systems Manager only;
// nothing listens to the internet. Delete the stack after the tests.
import * as cdk from "aws-cdk-lib";
import * as ec2 from "aws-cdk-lib/aws-ec2";
import * as iam from "aws-cdk-lib/aws-iam";
import * as s3 from "aws-cdk-lib/aws-s3";
import * as secrets from "aws-cdk-lib/aws-secretsmanager";

/** Local account on the Windows instance that signs in over RDP. */
const TEST_USER = "probe";

const app = new cdk.App();
const stack = new cdk.Stack(app, "UtsushiP0Ec2", {
  description: "utsushi P0: probe tests on Windows Server 2025 (temporary)",
});

// Public subnet without inbound rules: the instances need the internet only
// to reach Systems Manager, S3 and package mirrors. This avoids a NAT gateway.
const vpc = new ec2.Vpc(stack, "Vpc", {
  maxAzs: 1,
  natGateways: 0,
  subnetConfiguration: [{ name: "public", subnetType: ec2.SubnetType.PUBLIC }],
});

// The probe goes in, logs and screenshots come out.
const bucket = new s3.Bucket(stack, "Files", {
  blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL,
  enforceSSL: true,
  removalPolicy: cdk.RemovalPolicy.DESTROY,
  autoDeleteObjects: true,
});

// Letters and digits only, so that no shell needs to quote it. Windows wants
// three character classes; the generator includes each class it may use.
const password = new secrets.Secret(stack, "TestUserPassword", {
  description: `Password of the local user ${TEST_USER} on the utsushi test instance`,
  generateSecretString: { passwordLength: 24, excludePunctuation: true },
  removalPolicy: cdk.RemovalPolicy.DESTROY,
});

const role = new iam.Role(stack, "InstanceRole", {
  assumedBy: new iam.ServicePrincipal("ec2.amazonaws.com"),
  managedPolicies: [
    iam.ManagedPolicy.fromAwsManagedPolicyName("AmazonSSMManagedInstanceCore"),
  ],
});
bucket.grantReadWrite(role);
password.grantRead(role);

const clientGroup = new ec2.SecurityGroup(stack, "ClientGroup", { vpc });
const windowsGroup = new ec2.SecurityGroup(stack, "WindowsGroup", { vpc });
windowsGroup.addIngressRule(clientGroup, ec2.Port.tcp(3389), "RDP from the test client");

const windowsData = ec2.UserData.forWindows();
windowsData.addCommands(
  "$ErrorActionPreference = 'Stop'",
  `$secret = (Get-SECSecretValue -SecretId '${password.secretArn}' -Region '${stack.region}').SecretString`,
  "$secure = ConvertTo-SecureString $secret -AsPlainText -Force",
  `New-LocalUser -Name '${TEST_USER}' -Password $secure -PasswordNeverExpires`,
  // Not the built-in Administrator: that account gets no UAC prompts.
  `Add-LocalGroupMember -Group 'Administrators' -Member '${TEST_USER}'`,
  `Add-LocalGroupMember -Group 'Remote Desktop Users' -Member '${TEST_USER}'`,
);
const windows = new ec2.Instance(stack, "Windows", {
  vpc,
  role,
  securityGroup: windowsGroup,
  associatePublicIpAddress: true,
  instanceType: ec2.InstanceType.of(ec2.InstanceClass.T3, ec2.InstanceSize.MEDIUM),
  machineImage: ec2.MachineImage.fromSsmParameter(
    "/aws/service/ami-windows-latest/Windows_Server-2025-English-Full-Base",
    { os: ec2.OperatingSystemType.WINDOWS, userData: windowsData },
  ),
  requireImdsv2: true,
});

const clientData = ec2.UserData.forLinux();
clientData.addCommands(
  "export DEBIAN_FRONTEND=noninteractive",
  "apt-get update",
  "apt-get install -y xvfb freerdp3-x11",
  "snap install aws-cli --classic",
);
const client = new ec2.Instance(stack, "RdpClient", {
  vpc,
  role,
  securityGroup: clientGroup,
  associatePublicIpAddress: true,
  instanceType: ec2.InstanceType.of(ec2.InstanceClass.T3, ec2.InstanceSize.SMALL),
  machineImage: ec2.MachineImage.fromSsmParameter(
    "/aws/service/canonical/ubuntu/server/24.04/stable/current/amd64/hvm/ebs-gp3/ami-id",
    { os: ec2.OperatingSystemType.LINUX, userData: clientData },
  ),
  requireImdsv2: true,
});

new cdk.CfnOutput(stack, "BucketName", { value: bucket.bucketName });
new cdk.CfnOutput(stack, "SecretArn", { value: password.secretArn });
new cdk.CfnOutput(stack, "WindowsInstanceId", { value: windows.instanceId });
new cdk.CfnOutput(stack, "WindowsPrivateIp", { value: windows.instancePrivateIp });
new cdk.CfnOutput(stack, "ClientInstanceId", { value: client.instanceId });
new cdk.CfnOutput(stack, "TestUser", { value: TEST_USER });
