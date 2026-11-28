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
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\Uid\Uuid;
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

abstract class PasskeyCredentialValidatorTestCase extends UnitTestCase
{
    protected PasskeyJsonTransformerInterface&MockObject $jsonTransformer;
    protected PasskeyWebauthnFactoryInterface&MockObject $webauthnFactory;
    protected PasskeyEncodingTransformer $encoding;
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
    protected array $fixtures;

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

    protected function expectAttestationVerification(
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

    protected function expectAssertionVerification(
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

    protected function createInvalidCredentialRecordValidator(): object
    {
        return new class() {
            public function check(mixed ...$arguments): string
            {
                return 'invalid-record';
            }
        };
    }

    protected function createValidator(): PasskeyCredentialValidator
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

    protected function createConfiguration(): PasskeyConfiguration
    {
        return new PasskeyConfiguration(
            $this->fixtures['rpId'],
            $this->fixtures['rpName'],
            $this->fixtures['origin'],
            300,
            300
        );
    }

    protected function createPublicKeyCredential(
        AuthenticatorAssertionResponse|AuthenticatorAttestationResponse $response
    ): PublicKeyCredential {
        return new PublicKeyCredential('public-key', $this->fixtures['rawCredentialId'], $response);
    }

    protected function createCreationOptions(): PublicKeyCredentialCreationOptions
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

    protected function createRequestOptions(): RequestOptions
    {
        $userVerification = RequestOptions::USER_VERIFICATION_REQUIREMENT_REQUIRED;

        return new RequestOptions(
            $this->fixtures['challenge'],
            $this->fixtures['rpId'],
            userVerification: $userVerification
        );
    }

    protected function createCredentialRecord(string $credentialId): CredentialRecord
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

    protected function createChallenge(string $purpose): PasskeyChallenge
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

    protected function createStoredCredential(): PasskeyCredential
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
