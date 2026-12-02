<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use App\User\Infrastructure\Factory\PasskeyCredentialDescriptorFactory;
use App\User\Infrastructure\Factory\PasskeyPublicKeyOptionsFactory;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Webauthn\PublicKeyCredentialCreationOptions;
use Webauthn\PublicKeyCredentialRequestOptions;

final class PasskeyPublicKeyOptionsFactoryTest extends UnitTestCase
{
    private PasskeyJsonConverterInterface&MockObject $jsonConverter;
    private PasskeyEncodingTransformer $encoding;
    private string $rpId;
    private string $rawCredentialId;
    private string $challenge;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->jsonConverter = $this->createMock(PasskeyJsonConverterInterface::class);
        $this->encoding = new PasskeyEncodingTransformer();
        $this->rpId = $this->faker->domainName();
        $this->rawCredentialId = $this->faker->sha256();
        $this->challenge = $this->faker->sha256();
    }

    public function testRegistrationOptionsAreConvertedToJsonAndPayload(): void
    {
        $email = $this->faker->safeEmail();
        $userId = $this->faker->uuid();
        $displayName = $this->faker->name();
        $json = $this->faker->sha256();
        $payload = ['publicKey' => ['challenge' => $this->faker->sha256()]];
        $this->expectConversion(PublicKeyCredentialCreationOptions::class, $json, $payload);

        $options = $this->createFactory()->createRegistrationOptions(
            $email,
            $userId,
            $displayName,
            $this->challenge,
            [$this->createStoredCredential()]
        );

        self::assertSame($json, $options->getJson());
        self::assertSame($payload, $options->getPayload());
    }

    public function testAuthenticationOptionsAreConvertedToJsonAndPayload(): void
    {
        $json = $this->faker->sha256();
        $payload = ['challenge' => $this->faker->sha256()];
        $this->expectConversion(PublicKeyCredentialRequestOptions::class, $json, $payload);

        $options = $this->createFactory()->createAuthenticationOptions(
            $this->challenge,
            [$this->createStoredCredential()]
        );

        self::assertSame($json, $options->getJson());
        self::assertSame($payload, $options->getPayload());
    }

    /**
     * @param class-string $optionsClass
     * @param array<string, scalar|array|null> $payload
     */
    private function expectConversion(string $optionsClass, string $json, array $payload): void
    {
        $this->jsonConverter->expects($this->once())
            ->method('encodeOptions')
            ->with($this->isInstanceOf($optionsClass))
            ->willReturn($json);
        $this->jsonConverter->expects($this->once())
            ->method('optionsToArray')
            ->with($this->isInstanceOf($optionsClass))
            ->willReturn($payload);
    }

    private function createFactory(): PasskeyPublicKeyOptionsFactory
    {
        return new PasskeyPublicKeyOptionsFactory(
            new PasskeyConfiguration(
                $this->rpId,
                $this->faker->company(),
                [sprintf('https://%s', $this->rpId)],
                300,
                300
            ),
            new PasskeyCredentialDescriptorFactory($this->encoding),
            $this->jsonConverter
        );
    }

    private function createStoredCredential(): PasskeyCredential
    {
        return new PasskeyCredential(
            $this->faker->uuid(),
            $this->faker->uuid(),
            $this->encoding->encode($this->rawCredentialId),
            '{}',
            $this->faker->words(2, true),
            new DateTimeImmutable()
        );
    }
}
