<?php

declare(strict_types=1);

namespace App\Tests\Behat\AvatarContext;

use App\Tests\Behat\UserContext\UserOperationsState;
use App\User\Domain\Contract\AvatarStorageInterface;
use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;
use Symfony\Component\HttpFoundation\Response;

final class AvatarAssertionContext implements Context
{
    public function __construct(
        private readonly UserOperationsState $state,
        private readonly AvatarScenarioState $avatar,
        private readonly AvatarStorageDirectory $storageDirectory,
        private readonly AvatarStorageInterface $storage,
    ) {
    }

    /**
     * @Then the avatarUrl in the response should be null
     */
    public function theAvatarUrlInTheResponseShouldBeNull(): void
    {
        Assert::assertArrayHasKey('avatarUrl', $this->restJson());
        Assert::assertNull($this->restJson()['avatarUrl']);
    }

    /**
     * @Then the avatarUrl in the response should be a webp URL
     */
    public function theAvatarUrlInTheResponseShouldBeAWebpUrl(): void
    {
        $this->rememberAvatarPath($this->restJson()['avatarUrl'] ?? null);
    }

    /**
     * @Then the GraphQL avatarUrl should be null
     */
    public function theGraphQlAvatarUrlShouldBeNull(): void
    {
        Assert::assertNull($this->graphQlUser()['avatarUrl']);
    }

    /**
     * @Then the GraphQL avatarUrl should be a webp URL
     */
    public function theGraphQlAvatarUrlShouldBeAWebpUrl(): void
    {
        $this->rememberAvatarPath($this->graphQlUser()['avatarUrl'] ?? null);
    }

    /**
     * @Then the GraphQL response should contain an error
     */
    public function theGraphQlResponseShouldContainAnError(): void
    {
        $body = json_decode($this->avatar->graphQlBody(), true, 512, JSON_THROW_ON_ERROR);

        Assert::assertNotEmpty($body['errors'] ?? []);
    }

    /**
     * @Then the served avatar should be a :size x :height webp image
     */
    public function theServedAvatarShouldBeAWebpImage(int $size, int $height): void
    {
        $response = $this->response();
        Assert::assertSame(200, $response->getStatusCode());
        Assert::assertSame('image/webp', $response->headers->get('Content-Type'));

        $info = getimagesizefromstring((string) $response->getContent());
        Assert::assertIsArray($info);
        Assert::assertSame(IMAGETYPE_WEBP, $info[2]);
        Assert::assertSame([$size, $height], [$info[0], $info[1]]);
    }

    /**
     * @Then the served avatar should not contain EXIF or GPS metadata
     */
    public function theServedAvatarShouldNotContainMetadata(): void
    {
        $content = (string) $this->response()->getContent();

        foreach (['SENTINEL-EXIF-GPS', 'GPSLatitude', 'Exif'] as $marker) {
            Assert::assertStringNotContainsString($marker, $content);
        }
    }

    /**
     * @Then the served avatar should have safe delivery headers
     */
    public function theServedAvatarShouldHaveSafeDeliveryHeaders(): void
    {
        $headers = $this->response()->headers;

        Assert::assertSame('nosniff', $headers->get('X-Content-Type-Options'));
        Assert::assertSame('image/webp', $headers->get('Content-Type'));
        Assert::assertStringContainsString('immutable', (string) $headers->get('Cache-Control'));
        Assert::assertStringContainsString('public', (string) $headers->get('Cache-Control'));
        Assert::assertStringStartsWith('inline', (string) $headers->get('Content-Disposition'));
    }

    /**
     * @Then the number of stored avatars should be unchanged
     */
    public function theNumberOfStoredAvatarsShouldBeUnchanged(): void
    {
        Assert::assertSame($this->avatar->storedCountBefore(), $this->storageDirectory->count());
    }

    /**
     * @Then the number of stored avatars should have grown by :delta
     */
    public function theNumberOfStoredAvatarsShouldHaveGrownBy(int $delta): void
    {
        Assert::assertSame(
            $this->avatar->storedCountBefore() + $delta,
            $this->storageDirectory->count()
        );
    }

    /**
     * @Then the remembered avatar object should be gone
     */
    public function theRememberedAvatarObjectShouldBeGone(): void
    {
        Assert::assertNotSame('', $this->avatar->rememberedKey());
        Assert::assertNull($this->storage->get($this->avatar->rememberedKey()));
    }

    /**
     * @Then the remembered avatar object should still exist
     */
    public function theRememberedAvatarObjectShouldStillExist(): void
    {
        Assert::assertNotSame('', $this->avatar->rememberedKey());
        Assert::assertNotNull($this->storage->get($this->avatar->rememberedKey()));
    }

    private function rememberAvatarPath(array|string|null $url): void
    {
        Assert::assertIsString($url);
        Assert::assertMatchesRegularExpression(
            '#^https?://[^/]+/api/avatars/[a-f0-9]{32}\.webp$#',
            $url
        );
        $this->avatar->rememberAvatarPath((string) parse_url($url, PHP_URL_PATH));
    }

    /**
     * @return array<string, array<string, string>|string|null>
     */
    private function restJson(): array
    {
        $content = (string) $this->response()->getContent();
        $decoded = json_decode($content, true, 512, JSON_THROW_ON_ERROR);
        Assert::assertIsArray($decoded);

        return $decoded;
    }

    /**
     * @return array<string, array<string, string>|string|null>
     */
    private function graphQlUser(): array
    {
        $body = json_decode($this->avatar->graphQlBody(), true, 512, JSON_THROW_ON_ERROR);
        Assert::assertArrayNotHasKey('errors', $body, $this->avatar->graphQlBody());
        $data = $body['data'];
        $user = $data['user'] ?? $data['removeAvatarUser']['user'];
        Assert::assertIsArray($user);

        return $user;
    }

    private function response(): Response
    {
        $response = $this->state->response;
        Assert::assertInstanceOf(Response::class, $response);

        return $response;
    }
}
