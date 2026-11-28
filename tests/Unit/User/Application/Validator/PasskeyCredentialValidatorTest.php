<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Application\Factory\PasskeyVerifiedCredentialFactory;
use App\User\Application\Factory\PasskeyWebauthnFactoryInterface;
use App\User\Application\Resolver\PasskeyCredentialResponseResolver;
use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Application\Transformer\PasskeyJsonTransformerInterface;
use App\User\Application\Validator\PasskeyAssertionCredentialRecordValidator;
use App\User\Application\Validator\PasskeyAttestationCredentialRecordValidator;
use App\User\Application\Validator\PasskeyCredentialValidator;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\ValueObject\PasskeyChallengeContext;
use DateTimeImmutable;
use LogicException;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;
use stdClass;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;
use Symfony\Component\Uid\Uuid;
use TypeError;
use Webauthn\AuthenticatorAssertionResponse;
use Webauthn\AuthenticatorAssertionResponseValidator;
use Webauthn\AuthenticatorAttestationResponse;
use Webauthn\AuthenticatorAttestationResponseValidator;
use Webauthn\CredentialRecord;
use Webauthn\PublicKeyCredential;
use Webauthn\PublicKeyCredentialCreationOptions;
use Webauthn\PublicKeyCredentialRequestOptions as RequestOptions;
use Webauthn\PublicKeyCredentialRpEntity;
use Webauthn\PublicKeyCredentialUserEntity;
use Webauthn\TrustPath\EmptyTrustPath;

final class PasskeyCredentialValidatorTest extends UnitTestCase
{
    private PasskeyJsonTransformerInterface&MockObject $jsonTransformer;
    private PasskeyWebauthnFactoryInterface&MockObject $webauthnFactory;
    private PasskeyEncodingTransformer $encoding;
    /**
     * @var array{
     *     rpId: string,
     *     rpName: string,
     *     origin: string,
     *     email: string,
     *     userId: string,
     *     displayName: string,
     *     rawCredentialId: string,
     *     challengeId: string,
     *     challenge: string,
     *     passkeyId: string,
     *     credentialId: string,
     *     credentialPublicKey: string,
     *     credentialLabel: string
     * }
     */
    private array $fixtures;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->jsonTransformer = $this->createMock(PasskeyJsonTransformerInterface::class);
        $this->webauthnFactory = $this->createMock(PasskeyWebauthnFactoryInterface::class);
        $this->encoding = new PasskeyEncodingTransformer();
        $rpId = $this->faker->domainName();
        $this->fixtures = [
            'rpId' => $rpId,
            'rpName' => $this->faker->company(),
            'origin' => sprintf('https://%s', $rpId),
            'email' => $this->faker->safeEmail(),
            'userId' => $this->faker->uuid(),
            'displayName' => $this->faker->name(),
            'rawCredentialId' => $this->faker->sha256(),
            'challengeId' => $this->faker->uuid(),
            'challenge' => $this->faker->sha256(),
            'passkeyId' => $this->faker->uuid(),
            'credentialId' => $this->faker->sha256(),
            'credentialPublicKey' => $this->faker->sha256(),
            'credentialLabel' => $this->faker->words(2, true),
        ];
    }

    public function testExtractCredentialIdReturnsEncodedRawId(): void
    {
        $credential = $this->createPublicKeyCredential(
            $this->createMock(AuthenticatorAssertionResponse::class)
        );
        $this->jsonTransformer->expects($this->once())
            ->method('decodeCredential')
            ->with(['id' => 'payload'])
            ->willReturn($credential);

        self::assertSame(
            $this->encoding->encode($this->fixtures['rawCredentialId']),
            $this->createValidator()->extractCredentialId(['id' => 'payload'])
        );
    }

    public function testExtractCredentialIdRejectsInvalidPayload(): void
    {
        $this->jsonTransformer->expects($this->once())
            ->method('decodeCredential')
            ->willThrowException(new RuntimeException('Broken payload.'));

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential payload.');

        $this->createValidator()->extractCredentialId(['id' => 'payload']);
    }

    public function testVerifyAttestationReturnsVerifiedCredential(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $record = $this->createCredentialRecord($this->fixtures['rawCredentialId']);

        $this->expectAttestationVerification($response, $record);
        $this->jsonTransformer->method('encodeCredentialRecord')
            ->with($record)
            ->willReturn('record-json');

        $verified = $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );

        self::assertSame(
            $this->encoding->encode($this->fixtures['rawCredentialId']),
            $verified->getCredentialId()
        );
        self::assertSame('record-json', $verified->getCredentialRecord());
    }

    public function testVerifyAttestationRejectsAssertionResponse(): void
    {
        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential(
                $this->createMock(AuthenticatorAssertionResponse::class)
            ));

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Passkey attestation response is required.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationRejectsCredentialWithoutResponse(): void
    {
        $this->jsonTransformer->method('decodeCredential')->willReturn(new stdClass());

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential response.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationRejectsInvalidValidator(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')
            ->willReturn(new stdClass());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey attestation validator is invalid.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationRejectsInvalidValidatorResult(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')
            ->willReturn($this->createInvalidCredentialRecordValidator());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey attestation validator returned invalid record.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationWrapsValidatorFailure(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $validator = $this->createMock(AuthenticatorAttestationResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new RuntimeException('Invalid signature.'));

        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAssertionReturnsVerifiedCredential(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);
        $storedCredentialId = $this->faker->sha256();
        $verifiedCredentialId = $this->faker->sha256();
        $storedRecord = $this->createCredentialRecord($storedCredentialId);
        $verifiedRecord = $this->createCredentialRecord($verifiedCredentialId);

        $this->expectAssertionVerification($response, $storedRecord, $verifiedRecord);
        $this->jsonTransformer->method('encodeCredentialRecord')->with($verifiedRecord)
            ->willReturn('verified-record-json');

        $verified = $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );

        self::assertSame(
            $this->encoding->encode($verifiedCredentialId),
            $verified->getCredentialId()
        );
        self::assertSame('verified-record-json', $verified->getCredentialRecord());
    }

    public function testVerifyAssertionRejectsAttestationResponse(): void
    {
        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential(
                $this->createMock(AuthenticatorAttestationResponse::class)
            ));

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Passkey assertion response is required.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testVerifyAssertionRejectsInvalidValidator(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->webauthnFactory->method('createAssertionValidator')
            ->willReturn(new stdClass());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey assertion validator is invalid.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testVerifyAssertionRejectsInvalidValidatorResult(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCredentialRecord')
            ->willReturn($this->createCredentialRecord($this->faker->sha256()));
        $this->jsonTransformer->method('decodeRequestOptions')
            ->willReturn($this->createRequestOptions());
        $this->webauthnFactory->method('createAssertionValidator')
            ->willReturn($this->createInvalidCredentialRecordValidator());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey assertion validator returned invalid record.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testVerifyAssertionWrapsValidatorFailure(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);
        $validator = $this->createMock(AuthenticatorAssertionResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCredentialRecord')
            ->willReturn($this->createCredentialRecord($this->faker->sha256()));
        $this->jsonTransformer->method('decodeRequestOptions')
            ->willReturn($this->createRequestOptions());
        $this->webauthnFactory->method('createAssertionValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new RuntimeException('Invalid signature.'));

        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testExtractCredentialIdLetsPhpErrorsEscape(): void
    {
        $this->jsonTransformer->expects($this->once())
            ->method('decodeCredential')
            ->willThrowException(new TypeError('Programming error.'));

        $this->expectException(TypeError::class);

        $this->createValidator()->extractCredentialId(['id' => 'payload']);
    }

    public function testVerifyAttestationLetsPhpErrorsEscape(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $validator = $this->createMock(AuthenticatorAttestationResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new TypeError('Programming error.'));

        $this->expectException(TypeError::class);

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAssertionLetsPhpErrorsEscape(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);
        $validator = $this->createMock(AuthenticatorAssertionResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCredentialRecord')
            ->willReturn($this->createCredentialRecord($this->faker->sha256()));
        $this->jsonTransformer->method('decodeRequestOptions')
            ->willReturn($this->createRequestOptions());
        $this->webauthnFactory->method('createAssertionValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new TypeError('Programming error.'));

        $this->expectException(TypeError::class);

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    private function expectAttestationVerification(
        AuthenticatorAttestationResponse $response,
        CredentialRecord $record
    ): void {
        $options = $this->createCreationOptions();
        $validator = $this->createMock(AuthenticatorAttestationResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')->willReturn($options);
        $this->webauthnFactory->expects($this->once())
            ->method('createAttestationValidator')
            ->willReturn($validator);
        $validator->expects($this->once())
            ->method('check')
            ->with($response, $options, $this->fixtures['rpId'])
            ->willReturn($record);
    }

    private function expectAssertionVerification(
        AuthenticatorAssertionResponse $response,
        CredentialRecord $storedRecord,
        CredentialRecord $verifiedRecord
    ): void {
        $options = $this->createRequestOptions();
        $validator = $this->createMock(AuthenticatorAssertionResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCredentialRecord')->willReturn($storedRecord);
        $this->jsonTransformer->method('decodeRequestOptions')->willReturn($options);
        $this->webauthnFactory->expects($this->once())
            ->method('createAssertionValidator')
            ->willReturn($validator);
        $validator->expects($this->once())
            ->method('check')
            ->with(
                $storedRecord,
                $response,
                $options,
                $this->fixtures['rpId'],
                $this->fixtures['userId']
            )
            ->willReturn($verifiedRecord);
    }

    private function createInvalidCredentialRecordValidator(): object
    {
        return new class() {
            public function check(mixed ...$arguments): string
            {
                return 'invalid-record';
            }
        };
    }

    private function createValidator(): PasskeyCredentialValidator
    {
        return new PasskeyCredentialValidator(
            $this->jsonTransformer,
            $this->encoding,
            new PasskeyAttestationCredentialRecordValidator(
                $this->jsonTransformer,
                $this->webauthnFactory,
                $this->createConfiguration(),
                new PasskeyCredentialResponseResolver()
            ),
            new PasskeyAssertionCredentialRecordValidator(
                $this->jsonTransformer,
                $this->webauthnFactory,
                $this->createConfiguration(),
                new PasskeyCredentialResponseResolver()
            ),
            new PasskeyVerifiedCredentialFactory($this->encoding, $this->jsonTransformer)
        );
    }

    private function createConfiguration(): PasskeyConfiguration
    {
        return new PasskeyConfiguration(
            $this->fixtures['rpId'],
            $this->fixtures['rpName'],
            $this->fixtures['origin'],
            300,
            300
        );
    }

    private function createPublicKeyCredential(
        AuthenticatorAssertionResponse|AuthenticatorAttestationResponse $response
    ): PublicKeyCredential {
        return new PublicKeyCredential('public-key', $this->fixtures['rawCredentialId'], $response);
    }

    private function createCreationOptions(): PublicKeyCredentialCreationOptions
    {
        return new PublicKeyCredentialCreationOptions(
            new PublicKeyCredentialRpEntity($this->fixtures['rpName'], $this->fixtures['rpId']),
            new PublicKeyCredentialUserEntity(
                $this->fixtures['email'],
                $this->fixtures['userId'],
                $this->fixtures['displayName']
            ),
            $this->fixtures['challenge'],
            attestation: PublicKeyCredentialCreationOptions::ATTESTATION_CONVEYANCE_PREFERENCE_NONE
        );
    }

    private function createRequestOptions(): RequestOptions
    {
        $userVerification = RequestOptions::USER_VERIFICATION_REQUIREMENT_REQUIRED;

        return new RequestOptions(
            $this->fixtures['challenge'],
            $this->fixtures['rpId'],
            userVerification: $userVerification
        );
    }

    private function createCredentialRecord(string $credentialId): CredentialRecord
    {
        return new CredentialRecord(
            $credentialId,
            'public-key',
            [],
            'none',
            new EmptyTrustPath(),
            Uuid::v4(),
            $this->fixtures['credentialPublicKey'],
            $this->fixtures['userId'],
            0
        );
    }

    private function createChallenge(string $purpose): PasskeyChallenge
    {
        $createdAt = new DateTimeImmutable();

        return new PasskeyChallenge(
            $this->fixtures['challengeId'],
            $purpose,
            $this->fixtures['challenge'],
            '{}',
            $createdAt,
            $createdAt->modify('+5 minutes'),
            new PasskeyChallengeContext($this->fixtures['email'], userId: $this->fixtures['userId'])
        );
    }

    private function createStoredCredential(): PasskeyCredential
    {
        return new PasskeyCredential(
            $this->fixtures['passkeyId'],
            $this->fixtures['userId'],
            $this->fixtures['credentialId'],
            '{"record":true}',
            $this->fixtures['credentialLabel'],
            new DateTimeImmutable()
        );
    }
}
