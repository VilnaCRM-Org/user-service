<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\ValueObject;

use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Mapping\Factory\ClassMetadataFactory;
use Symfony\Component\Serializer\Mapping\Loader\YamlFileLoader;
use Symfony\Component\Serializer\NameConverter\MetadataAwareNameConverter;
use Symfony\Component\Serializer\Normalizer\DateTimeNormalizer;
use Symfony\Component\Serializer\Normalizer\ObjectNormalizer;
use Symfony\Component\Serializer\Serializer;

final class OAuthStatePayloadTest extends UnitTestCase
{
    public function testConstructorSetsAllProperties(): void
    {
        $provider = $this->faker->word();
        $codeVerifier = $this->faker->sha256();
        $flowBindingHash = $this->faker->sha256();
        $redirectUri = $this->faker->url();
        $createdAt = new DateTimeImmutable();

        $payload = new OAuthStatePayload(
            provider: $provider,
            codeVerifier: $codeVerifier,
            flowBindingHash: $flowBindingHash,
            redirectUri: $redirectUri,
            createdAt: $createdAt,
        );

        $this->assertSame($provider, $payload->provider);
        $this->assertSame($codeVerifier, $payload->codeVerifier);
        $this->assertSame(
            $flowBindingHash,
            $payload->flowBindingHash
        );
        $this->assertSame($redirectUri, $payload->redirectUri);
        $this->assertSame($createdAt, $payload->createdAt);
    }

    public function testEqualsReturnsTrueForIdenticalPayloads(): void
    {
        $payload1 = $this->createPayload();
        $payload2 = new OAuthStatePayload(
            $payload1->provider,
            $payload1->codeVerifier,
            $payload1->flowBindingHash,
            $payload1->redirectUri,
            $payload1->createdAt,
        );

        $this->assertTrue($payload1->equals($payload2));
    }

    public function testEqualsReturnsFalseForDifferentProvider(): void
    {
        $base = $this->createPayload();
        $differentProvider = sprintf('%s-%s', $base->provider, $this->faker->lexify('????'));

        $other = new OAuthStatePayload(
            $differentProvider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
        );

        $this->assertFalse($base->equals($other));
    }

    public function testEqualsReturnsFalseForDifferentCodeVerifier(): void
    {
        $base = $this->createPayload();

        $other = new OAuthStatePayload(
            $base->provider,
            $this->faker->sha256(),
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
        );

        $this->assertFalse($base->equals($other));
    }

    public function testEqualsReturnsFalseForDifferentFlowBindingHash(): void
    {
        $base = $this->createPayload();

        $other = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $this->faker->sha256(),
            $base->redirectUri,
            $base->createdAt,
        );

        $this->assertFalse($base->equals($other));
    }

    public function testEqualsReturnsFalseForDifferentRedirectUri(): void
    {
        $base = $this->createPayload();

        $other = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $this->faker->url(),
            $base->createdAt,
        );

        $this->assertFalse($base->equals($other));
    }

    public function testEqualsComparesTheCreationTimeByValue(): void
    {
        $base = $this->createPayload();
        $sameMoment = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            DateTimeImmutable::createFromInterface($base->createdAt),
        );

        $this->assertNotSame($base->createdAt, $sameMoment->createdAt);
        $this->assertTrue($base->equals($sameMoment));
    }

    public function testEqualsReturnsFalseForDifferentCreatedAt(): void
    {
        $base = $this->createPayload();

        $other = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            new DateTimeImmutable('2020-01-01'),
        );

        $this->assertFalse($base->equals($other));
    }

    public function testLinkUserIdDefaultsToNull(): void
    {
        $this->assertNull($this->createPayload()->linkUserId);
    }

    public function testEqualsReturnsFalseForDifferentLinkUserId(): void
    {
        $base = $this->createPayload();
        $linked = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
            $this->faker->uuid(),
        );

        $this->assertFalse($base->equals($linked));
        $this->assertFalse($linked->equals($base));
    }

    public function testEqualsReturnsTrueForSameLinkUserId(): void
    {
        $userId = $this->faker->uuid();
        $base = $this->createPayload();
        $first = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
            $userId,
        );
        $second = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
            $userId,
        );

        $this->assertTrue($first->equals($second));
    }

    public function testLinkSessionIdDefaultsToNull(): void
    {
        $this->assertNull($this->createPayload()->linkSessionId);
    }

    public function testEqualsComparesTheLinkSessionId(): void
    {
        $base = $this->createPayload();
        $build = static fn (string $sessionId): OAuthStatePayload => new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
            'user-id',
            $sessionId,
        );

        $this->assertTrue($build('a')->equals($build('a')));
        $this->assertFalse($build('a')->equals($build('b')));
    }

    public function testLinkBindingSurvivesTheJsonRoundTripOfTheStateStore(): void
    {
        $serializer = $this->createStateSerializer();
        $base = $this->createPayload();
        $payload = new OAuthStatePayload(
            $base->provider,
            $base->codeVerifier,
            $base->flowBindingHash,
            $base->redirectUri,
            $base->createdAt,
            'user-id',
            'session-id',
        );

        $json = $serializer->serialize($payload, 'json');
        $restored = $serializer->deserialize($json, OAuthStatePayload::class, 'json');

        $this->assertStringContainsString('"link_user_id":"user-id"', $json);
        $this->assertStringContainsString('"link_session_id":"session-id"', $json);

        $this->assertSame('user-id', $restored->linkUserId);
        $this->assertSame('session-id', $restored->linkSessionId);
    }

    private function createStateSerializer(): Serializer
    {
        $metadata = new ClassMetadataFactory(new YamlFileLoader(
            dirname(__DIR__, 5) . '/config/serialization/OAuthStatePayload.yaml'
        ));

        return new Serializer(
            [
                new DateTimeNormalizer(),
                new ObjectNormalizer($metadata, new MetadataAwareNameConverter($metadata)),
            ],
            [new JsonEncoder()]
        );
    }

    private function createPayload(): OAuthStatePayload
    {
        return new OAuthStatePayload(
            provider: $this->faker->word(),
            codeVerifier: $this->faker->sha256(),
            flowBindingHash: $this->faker->sha256(),
            redirectUri: $this->faker->url(),
            createdAt: new DateTimeImmutable(),
        );
    }
}
